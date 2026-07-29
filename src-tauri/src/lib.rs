//! PROTOTYPE ONLY.
//!
//! This backend answers one question: can a small Tauri shell expose real
//! Parquet structure and fully executed DataFusion plans without moving large
//! Arrow state into the webview? It deliberately keeps all state in memory.

use std::collections::BTreeSet;
use std::fmt::Debug;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, SecondsFormat, Utc};
use datafusion::arrow::array::Array;
use datafusion::arrow::util::display::array_value_to_string;
use datafusion::parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use datafusion::parquet::basic::{ConvertedType, Repetition, Type as PhysicalType};
use datafusion::parquet::file::metadata::ParquetMetaData;
use datafusion::parquet::file::statistics::{Statistics, ValueStatistics};
use datafusion::parquet::schema::types::Type as ParquetType;
use datafusion::physical_plan::{displayable, execute_stream};
use datafusion::prelude::{ParquetReadOptions, SQLOptions, SessionContext};
use futures::StreamExt;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::{Mutex, RwLock};

const TABLE_NAME: &str = "data";
const DEFAULT_PAGE_SIZE: usize = 100;
const MAX_PAGE_SIZE: usize = 500;
const MAX_PREVIEW_ROWS: usize = 500;
const MAX_BATCH_SUMMARIES: usize = 64;
const MAX_CELL_CHARS: usize = 4_096;

type CommandResult<T> = Result<T, String>;

#[derive(Default)]
struct AppState {
    current: RwLock<Option<CurrentFile>>,
    run_gate: Mutex<()>,
    session_sequence: AtomicU64,
    run_sequence: AtomicU64,
}

#[derive(Clone)]
struct CurrentFile {
    path: PathBuf,
    stamp: FileStamp,
    metadata: Arc<ParquetMetaData>,
    overview: FileOverview,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FileStamp {
    bytes: u64,
    modified_nanos: u128,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OpenFileResponse {
    canceled: bool,
    overview: Option<FileOverview>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FileOverview {
    session_id: String,
    source_name: String,
    source_path: String,
    source_revision: String,
    file_size: u64,
    parquet_version: String,
    created_by: String,
    row_count: u64,
    row_group_count: usize,
    leaf_column_count: usize,
    compressed_bytes: u64,
    uncompressed_bytes: u64,
    footer_bytes: u64,
    modified_at: String,
    codec_summary: Vec<String>,
    has_column_index: bool,
    has_offset_index: bool,
    has_bloom_filter: bool,
    schema: Vec<SchemaField>,
    warnings: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SchemaField {
    id: String,
    name: String,
    logical_type: String,
    physical_type: String,
    repetition: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    field_id: Option<i32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    children: Vec<SchemaField>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RowGroupPage {
    offset: usize,
    limit: usize,
    total: usize,
    items: Vec<RowGroup>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RowGroup {
    ordinal: usize,
    rows: u64,
    columns: usize,
    compressed_bytes: u64,
    uncompressed_bytes: u64,
    offset: u64,
    total_byte_size: u64,
    index_coverage: f64,
    bloom_coverage: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    sort_key: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ColumnChunkPage {
    row_group: usize,
    offset: usize,
    limit: usize,
    total: usize,
    items: Vec<ColumnChunk>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ColumnChunk {
    row_group: usize,
    ordinal: usize,
    path: String,
    physical_type: String,
    logical_type: String,
    codec: String,
    encodings: Vec<String>,
    values: u64,
    null_count: Option<u64>,
    compressed_bytes: u64,
    uncompressed_bytes: u64,
    data_offset: i64,
    min: String,
    max: String,
    column_index: &'static str,
    offset_index: &'static str,
    bloom_filter: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct QueryResult {
    run_id: String,
    status: RunStatus,
    duration_ms: u64,
    sql: String,
    logical_plan: String,
    physical_plan: String,
    metrics_plan: String,
    columns: Vec<ResultColumn>,
    rows: Vec<Vec<Value>>,
    total_rows: u64,
    total_batches: usize,
    batches: Vec<ArrowBatchSummary>,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum RunStatus {
    Completed,
}

#[derive(Serialize)]
struct ResultColumn {
    name: String,
    #[serde(rename = "type")]
    data_type: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ArrowBatchSummary {
    id: String,
    partition: usize,
    sequence: usize,
    rows: usize,
    columns: usize,
    logical_bytes: usize,
    allocation_bytes: usize,
    null_count: usize,
    schema_fingerprint: String,
    layout_signature: String,
}

#[tauri::command]
async fn pick_parquet(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<OpenFileResponse> {
    let selected = app
        .dialog()
        .file()
        .set_title("Open a Parquet file")
        .add_filter("Apache Parquet", &["parquet", "pq"])
        .blocking_pick_file();

    let Some(selected) = selected else {
        return Ok(OpenFileResponse {
            canceled: true,
            overview: None,
        });
    };

    let path = selected
        .into_path()
        .map_err(|_| "The selected item is not a local filesystem path".to_string())?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let current = tauri::async_runtime::spawn_blocking(move || load_parquet(path, session_number))
        .await
        .map_err(|error| format!("Parquet inspection worker failed: {error}"))??;

    let overview = current.overview.clone();
    *state.current.write().await = Some(current);

    Ok(OpenFileResponse {
        canceled: false,
        overview: Some(overview),
    })
}

#[tauri::command]
async fn get_row_groups(
    state: State<'_, AppState>,
    offset: usize,
    limit: usize,
) -> CommandResult<RowGroupPage> {
    let current = current_file(&state).await?;
    ensure_unchanged(&current)?;
    let total = current.metadata.num_row_groups();
    let (start, end, effective_limit) = page_bounds(total, offset, limit);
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

#[tauri::command]
async fn get_column_chunks(
    state: State<'_, AppState>,
    row_group: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<ColumnChunkPage> {
    let current = current_file(&state).await?;
    ensure_unchanged(&current)?;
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
    let (start, end, effective_limit) = page_bounds(total, offset, limit);
    let items = group.columns()[start..end]
        .iter()
        .enumerate()
        .map(|(relative, column)| column_chunk_summary(row_group, start + relative, column))
        .collect();

    Ok(ColumnChunkPage {
        row_group,
        offset: start,
        limit: effective_limit,
        total,
        items,
    })
}

#[tauri::command]
async fn run_query(
    state: State<'_, AppState>,
    sql: String,
    preview_rows: usize,
) -> CommandResult<QueryResult> {
    let sql = sql.trim().to_string();
    if sql.is_empty() {
        return Err("SQL is empty".to_string());
    }

    // The first prototype intentionally allows one complete run at a time.
    let _run_guard = state.run_gate.lock().await;
    let current = current_file(&state).await?;
    ensure_unchanged(&current)?;
    let run_number = state.run_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let run_id = make_scoped_id("run", run_number);
    let started = Instant::now();

    let path = current
        .path
        .to_str()
        .ok_or_else(|| "The selected file path is not valid UTF-8".to_string())?;
    let context = SessionContext::new();
    context
        .register_parquet(TABLE_NAME, path, ParquetReadOptions::default())
        .await
        .map_err(|error| {
            format!("Could not register selected Parquet file as `{TABLE_NAME}`: {error}")
        })?;

    let sql_options = SQLOptions::new()
        .with_allow_ddl(false)
        .with_allow_dml(false)
        .with_allow_statements(false);
    let dataframe = context
        .sql_with_options(&sql, sql_options)
        .await
        .map_err(|error| format!("SQL planning failed: {error}"))?;

    let unoptimized = dataframe.logical_plan().display_indent_schema().to_string();
    let optimized = dataframe
        .clone()
        .into_optimized_plan()
        .map_err(|error| format!("Logical optimization failed: {error}"))?
        .display_indent_schema()
        .to_string();
    let logical_plan = format!(
        "== Unoptimized Logical Plan ==\n{unoptimized}\n\n== Optimized Logical Plan ==\n{optimized}"
    );

    // Retain this exact Arc and execute it directly: metrics mutate on the plan
    // instances that actually ran.
    let physical = dataframe
        .create_physical_plan()
        .await
        .map_err(|error| format!("Physical planning failed: {error}"))?;
    let physical_plan = displayable(physical.as_ref())
        .set_show_schema(true)
        .indent(true)
        .to_string();
    let output_schema = physical.schema();
    let columns = output_schema
        .fields()
        .iter()
        .map(|field| ResultColumn {
            name: field.name().clone(),
            data_type: field.data_type().to_string(),
        })
        .collect();

    let preview_limit = preview_rows.min(MAX_PREVIEW_ROWS);
    let mut rows = Vec::with_capacity(preview_limit);
    let mut total_rows = 0_u64;
    let mut total_batches = 0_usize;
    let mut batches = Vec::new();
    let mut stream = execute_stream(Arc::clone(&physical), context.task_ctx())
        .map_err(|error| format!("Query execution could not start: {error}"))?;

    while let Some(batch) = stream.next().await {
        let batch = batch.map_err(|error| format!("Query execution failed: {error}"))?;
        let sequence = total_batches;
        total_rows = total_rows.saturating_add(batch.num_rows() as u64);
        total_batches += 1;

        if batches.len() < MAX_BATCH_SUMMARIES {
            batches.push(batch_summary(&run_id, sequence, &batch));
        }

        let remaining = preview_limit.saturating_sub(rows.len());
        for row_index in 0..remaining.min(batch.num_rows()) {
            let mut row = Vec::with_capacity(batch.num_columns());
            for column in batch.columns() {
                if column.is_null(row_index) {
                    row.push(Value::Null);
                } else {
                    let value =
                        array_value_to_string(column.as_ref(), row_index).map_err(|error| {
                            format!("Could not format query preview value: {error}")
                        })?;
                    row.push(Value::String(truncate_chars(value, MAX_CELL_CHARS)));
                }
            }
            rows.push(row);
        }
    }

    // Metrics are only complete after every output batch has been drained.
    let metrics_plan =
        datafusion::physical_plan::display::DisplayableExecutionPlan::with_full_metrics(
            physical.as_ref(),
        )
        .set_show_schema(true)
        .indent(true)
        .to_string();

    Ok(QueryResult {
        run_id,
        status: RunStatus::Completed,
        duration_ms: elapsed_millis(started),
        sql,
        logical_plan,
        physical_plan,
        metrics_plan,
        columns,
        rows,
        total_rows,
        total_batches,
        batches,
    })
}

async fn current_file(state: &State<'_, AppState>) -> CommandResult<CurrentFile> {
    state
        .current
        .read()
        .await
        .clone()
        .ok_or_else(|| "Open a Parquet file first".to_string())
}

fn load_parquet(path: PathBuf, session_number: u64) -> CommandResult<CurrentFile> {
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
    let metadata = Arc::clone(builder.metadata());

    let overview = build_overview(&path, stamp, footer_bytes, &metadata, session_number);
    Ok(CurrentFile {
        path,
        stamp,
        metadata,
        overview,
    })
}

fn build_overview(
    path: &Path,
    stamp: FileStamp,
    footer_bytes: u64,
    metadata: &ParquetMetaData,
    session_number: u64,
) -> FileOverview {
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

    FileOverview {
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
                format!(
                    "column#{} {} NULLS {}",
                    column.column_idx,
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
        offset_index: declared_availability(column.offset_index_offset().is_some()),
        bloom_filter: declared_availability(column.bloom_filter_offset().is_some()),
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

fn batch_summary(
    run_id: &str,
    sequence: usize,
    batch: &datafusion::arrow::record_batch::RecordBatch,
) -> ArrowBatchSummary {
    let schema_signature = batch
        .schema()
        .fields()
        .iter()
        .map(|field| {
            format!(
                "{}:{}:{}",
                field.name(),
                field.data_type(),
                field.is_nullable()
            )
        })
        .collect::<Vec<_>>()
        .join("|");
    let layout = batch
        .columns()
        .iter()
        .map(|array| {
            format!(
                "{}:{}:{}:{}:{}",
                array.data_type(),
                array.len(),
                array.offset(),
                array.null_count(),
                array.get_buffer_memory_size()
            )
        })
        .collect::<Vec<_>>()
        .join("|");

    ArrowBatchSummary {
        id: format!("{run_id}-batch-{sequence}"),
        partition: 0,
        sequence,
        rows: batch.num_rows(),
        columns: batch.num_columns(),
        logical_bytes: batch
            .columns()
            .iter()
            .map(|array| array.get_buffer_memory_size())
            .sum(),
        allocation_bytes: batch.get_array_memory_size(),
        null_count: batch.columns().iter().map(|array| array.null_count()).sum(),
        schema_fingerprint: format!("schema·{:016x}", fnv1a(schema_signature.as_bytes())),
        layout_signature: format!("layout·{:016x}", fnv1a(layout.as_bytes())),
    }
}

fn ensure_unchanged(current: &CurrentFile) -> CommandResult<()> {
    let metadata = current
        .path
        .metadata()
        .map_err(|error| format!("The selected file is no longer accessible: {error}"))?;
    let observed = file_stamp(&metadata)?;
    if observed != current.stamp {
        return Err(
            "The selected file changed after it was opened. Reopen it before inspecting or running SQL."
                .to_string(),
        );
    }
    Ok(())
}

fn file_stamp(metadata: &std::fs::Metadata) -> CommandResult<FileStamp> {
    let modified = metadata
        .modified()
        .map_err(|error| format!("Could not read file modification time: {error}"))?;
    let modified_nanos = modified
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "File modification time is before the Unix epoch".to_string())?
        .as_nanos();
    Ok(FileStamp {
        bytes: metadata.len(),
        modified_nanos,
    })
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

fn page_bounds(total: usize, offset: usize, requested_limit: usize) -> (usize, usize, usize) {
    let start = offset.min(total);
    let effective_limit = if requested_limit == 0 {
        DEFAULT_PAGE_SIZE
    } else {
        requested_limit.min(MAX_PAGE_SIZE)
    };
    let end = start.saturating_add(effective_limit).min(total);
    (start, end, effective_limit)
}

fn coverage(present: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        present as f64 / total as f64
    }
}

fn nonnegative(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn elapsed_millis(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn make_scoped_id(prefix: &str, sequence: u64) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{prefix}-{nanos:x}-{sequence:x}")
}

fn source_revision(path: &Path, stamp: FileStamp) -> String {
    let material = format!(
        "{}:{}:{}",
        path.display(),
        stamp.bytes,
        stamp.modified_nanos
    );
    format!("rev·{:016x}", fnv1a(material.as_bytes()))
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn truncate_chars(value: String, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value;
    }
    let mut output: String = value.chars().take(max_chars).collect();
    output.push('…');
    output
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            pick_parquet,
            get_row_groups,
            get_column_chunks,
            run_query
        ])
        .run(tauri::generate_context!())
        .expect("error while running the Prisena prototype");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parquet_fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test-data/prisena-demo.parquet")
    }

    #[test]
    fn inspects_real_parquet_metadata() {
        let current = load_parquet(parquet_fixture(), 1).expect("fixture should open");
        assert!(current.overview.row_count > 0);
        assert!(current.overview.row_group_count > 0);
        assert!(!current.overview.schema.is_empty());

        let group = current.metadata.row_group(0);
        let summary = row_group_summary(0, group);
        assert_eq!(summary.ordinal, 0);
        assert!(summary.rows > 0);
        assert!(summary.columns > 0);

        let chunk = column_chunk_summary(0, 0, group.column(0));
        assert_eq!(chunk.row_group, 0);
        assert_eq!(chunk.ordinal, 0);
        assert!(!chunk.path.is_empty());

        let json = serde_json::to_value(&current.overview).expect("overview should serialize");
        assert!(json.get("sourcePath").is_some());
        assert!(json.get("rowGroupCount").is_some());
        assert!(json.get("leafColumnCount").is_some());
    }

    #[test]
    fn paginates_wide_column_windows_without_truncation() {
        assert_eq!(page_bounds(257, 0, 100), (0, 100, 100));
        assert_eq!(page_bounds(257, 100, 100), (100, 200, 100));
        assert_eq!(page_bounds(257, 200, 100), (200, 257, 100));
        assert_eq!(page_bounds(257, 257, 100), (257, 257, 100));
    }

    #[tokio::test]
    async fn executes_real_datafusion_query_to_terminal_metrics() {
        let path = parquet_fixture();
        let expected_rows = load_parquet(path.clone(), 2)
            .expect("fixture metadata should open")
            .overview
            .row_count
            .to_string();
        let context = SessionContext::new();
        context
            .register_parquet(
                TABLE_NAME,
                path.to_str().expect("fixture path should be UTF-8"),
                ParquetReadOptions::default(),
            )
            .await
            .expect("fixture should register");

        let dataframe = context
            .sql("SELECT trip_id FROM data")
            .await
            .expect("query should plan");
        let physical = dataframe
            .create_physical_plan()
            .await
            .expect("physical plan should build");
        let mut stream =
            execute_stream(Arc::clone(&physical), context.task_ctx()).expect("query should start");
        let mut values = Vec::new();

        while let Some(batch) = stream.next().await {
            let batch = batch.expect("query batch should succeed");
            for row in 0..batch.num_rows() {
                values.push(
                    array_value_to_string(batch.column(0).as_ref(), row)
                        .expect("count should format"),
                );
            }
        }

        assert_eq!(values.len().to_string(), expected_rows);
        let metrics =
            datafusion::physical_plan::display::DisplayableExecutionPlan::with_full_metrics(
                physical.as_ref(),
            )
            .indent(true)
            .to_string();
        assert!(metrics.contains("DataSourceExec"));
        assert!(metrics.contains("output_rows"));
    }
}
