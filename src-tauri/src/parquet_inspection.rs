//! Revision-bound Parquet structure and inline-data inspection.
//!
//! This module deliberately stays below the query/run seam. It reads one
//! already-authorized inspection session, validates every structural ordinal,
//! and returns bounded native evidence without creating a DataFusion Run or
//! Plan artifact.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use datafusion::arrow::array::{Array, RecordBatchReader};
use datafusion::arrow::util::display::array_value_to_string;
use datafusion::parquet::arrow::ProjectionMask;
use datafusion::parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use datafusion::parquet::file::metadata::{ColumnChunkMetaData, ParquetMetaData};
#[allow(deprecated)]
use datafusion::parquet::format::{PageHeader, PageType};
use datafusion::parquet::thrift::TSerializable;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thrift::protocol::TCompactInputProtocol;

use super::{CommandResult, ParquetSubject, ensure_unchanged, truncate_chars};

const DEFAULT_PAGE_METADATA_LIMIT: usize = 100;
const MAX_PAGE_METADATA_LIMIT: usize = 500;
const MAX_PHYSICAL_PAGES_PER_COLUMN_CHUNK: usize = 100_000;
const MAX_PAGE_HEADER_BYTES: u64 = 64 * 1_024;
const MAX_PAGE_WARNINGS: usize = 16;

const DEFAULT_PREVIEW_LIMIT: usize = 50;
const MAX_PREVIEW_LIMIT: usize = 100;
const MAX_PREVIEW_LEAF_COLUMNS: usize = 64;
const MAX_PREVIEW_CELL_CHARS: usize = 4_096;
const MAX_SCHEMA_FIELD_PATH_CHARS: usize = 4_096;
const MAX_PREVIEW_RESPONSE_BYTES: usize = 2 * 1_024 * 1_024;
const PREVIEW_RESPONSE_RESERVE_BYTES: usize = 64 * 1_024;

#[derive(Clone, Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(super) enum ParquetPreviewScope {
    File,
    SchemaField {
        field_path: String,
    },
    RowGroup {
        row_group: usize,
    },
    ColumnChunk {
        row_group: usize,
        column: usize,
    },
    Page {
        row_group: usize,
        column: usize,
        page: usize,
    },
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ParquetPagePage {
    row_group: usize,
    column: usize,
    offset: usize,
    limit: usize,
    total: usize,
    items: Vec<ParquetPage>,
    warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ParquetPage {
    row_group: usize,
    column: usize,
    ordinal: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    data_page_ordinal: Option<usize>,
    kind: ParquetPageKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    encoding: Option<String>,
    offset: u64,
    header_bytes: u64,
    compressed_bytes: u64,
    uncompressed_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    num_values: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    num_rows: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    num_nulls: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    first_row_index: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    row_count: Option<u64>,
    row_range_source: RowRangeSource,
    preview_available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    preview_unavailable_reason: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum ParquetPageKind {
    Dictionary,
    DataPageV1,
    DataPageV2,
    Index,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum RowRangeSource {
    OffsetIndex,
    PageHeader,
    FlatValueCount,
    Unknown,
}

#[derive(Debug, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(super) enum ParquetDataPreview {
    Rows {
        evidence_origin: &'static str,
        semantics: PreviewSemantics,
        offset: usize,
        limit: usize,
        total: u64,
        columns: Vec<PreviewColumn>,
        rows: Vec<Vec<Value>>,
        row_group_ordinals: Vec<usize>,
        captured_leaf_columns: usize,
        total_leaf_columns: usize,
        byte_limited: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        row_range_source: Option<RowRangeSource>,
        warnings: Vec<String>,
    },
    Unavailable {
        evidence_origin: &'static str,
        code: &'static str,
        message: String,
        warnings: Vec<String>,
    },
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum PreviewSemantics {
    LogicalRows,
    ColumnValues,
    PageRows,
    /// The rows as one Paimon data file stores them, before merge, delete-marker
    /// application, deletion-vector masking, or schema-evolution mapping, and
    /// including Paimon system columns. Evidence about the file, not the table.
    PhysicalFileRows,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PreviewColumn {
    name: String,
    #[serde(rename = "type")]
    data_type: String,
}

#[derive(Debug)]
struct PreviewReadPlan {
    row_groups: Option<Vec<usize>>,
    source_row_group: Option<usize>,
    leaf_columns: Vec<usize>,
    captured_leaf_columns: usize,
    total_leaf_columns: usize,
    scope_first_row: u64,
    scope_rows: u64,
    semantics: PreviewSemantics,
    row_range_source: Option<RowRangeSource>,
    warnings: Vec<String>,
}

#[derive(Debug, Default)]
struct BoundedWarnings {
    retained: BTreeSet<String>,
    omitted_observations: usize,
}

impl BoundedWarnings {
    fn push(&mut self, warning: impl Into<String>) {
        let warning = warning.into();
        if self.retained.contains(&warning) {
            return;
        }
        // Reserve the final slot for an omission summary whenever more warning
        // observations arrive than the response may retain.
        if self.retained.len() < MAX_PAGE_WARNINGS.saturating_sub(1) {
            self.retained.insert(warning);
        } else {
            self.omitted_observations = self.omitted_observations.saturating_add(1);
        }
    }

    fn finish(self) -> Vec<String> {
        let mut warnings = self.retained.into_iter().collect::<Vec<_>>();
        if self.omitted_observations > 0 {
            warnings.push(format!(
                "{} additional Page warning observations were omitted by the {MAX_PAGE_WARNINGS}-warning response limit.",
                self.omitted_observations
            ));
        }
        warnings
    }
}

pub(super) fn get_parquet_pages(
    current: &ParquetSubject,
    row_group: usize,
    column: usize,
    offset: usize,
    requested_limit: usize,
) -> CommandResult<ParquetPagePage> {
    ensure_unchanged(current)?;
    let (pages, warnings) = scan_column_chunk_pages(current, row_group, column)?;
    ensure_unchanged(current)?;

    let total = pages.len();
    let limit = metadata_limit(requested_limit);
    let start = offset.min(total);
    let end = start.saturating_add(limit).min(total);
    Ok(ParquetPagePage {
        row_group,
        column,
        offset: start,
        limit,
        total,
        items: pages[start..end].to_vec(),
        warnings,
    })
}

/// Inline preview of one Paimon data file.
///
/// This is the same read as the whole-file Parquet preview; only its label
/// differs, because the rows mean something different here. Reusing one
/// implementation keeps one preview contract rather than two (ADR-0025).
/// Relabel a preview taken through a Paimon File Reference.
///
/// Every row read through such a reference is a row of one data file, whatever
/// sub-scope produced it. Leaving the whole-file and Row Group scopes labelled
/// "logical rows" would invite the exact misreading the Physical File Rows label
/// exists to prevent: that these are the table's merged rows. Column-value and
/// Page scopes already name something unambiguously file-internal.
pub(super) fn relabel_as_physical_file_rows(preview: &mut ParquetDataPreview) {
    if let ParquetDataPreview::Rows { semantics, .. } = preview
        && matches!(semantics, PreviewSemantics::LogicalRows)
    {
        *semantics = PreviewSemantics::PhysicalFileRows;
    }
}

pub(super) fn preview_physical_file_rows(
    current: &ParquetSubject,
    offset: usize,
    requested_limit: usize,
) -> CommandResult<ParquetDataPreview> {
    let mut preview =
        preview_parquet_data(current, ParquetPreviewScope::File, offset, requested_limit)?;
    if let ParquetDataPreview::Rows { semantics, .. } = &mut preview {
        *semantics = PreviewSemantics::PhysicalFileRows;
    }
    Ok(preview)
}

pub(super) fn preview_parquet_data(
    current: &ParquetSubject,
    scope: ParquetPreviewScope,
    offset: usize,
    requested_limit: usize,
) -> CommandResult<ParquetDataPreview> {
    ensure_unchanged(current)?;
    let plan = match build_preview_plan(current, &scope)? {
        PreviewPlanOutcome::Readable(plan) => plan,
        PreviewPlanOutcome::Unavailable {
            code,
            message,
            warnings,
        } => {
            ensure_unchanged(current)?;
            return Ok(ParquetDataPreview::Unavailable {
                evidence_origin: "native",
                code,
                message,
                warnings,
            });
        }
    };

    let limit = preview_limit(requested_limit);
    let start = u64::try_from(offset)
        .unwrap_or(u64::MAX)
        .min(plan.scope_rows);
    let remaining = plan.scope_rows.saturating_sub(start);
    let rows_to_read = remaining.min(limit as u64);
    let absolute_offset = plan.scope_first_row.saturating_add(start);
    let reader_offset = usize::try_from(absolute_offset)
        .map_err(|_| "The requested Parquet preview offset is too large for this platform")?;
    let reader_limit = usize::try_from(rows_to_read)
        .map_err(|_| "The requested Parquet preview limit is too large for this platform")?;

    let file = File::open(&current.path)
        .map_err(|error| format!("Could not open selected Parquet file for preview: {error}"))?;
    let schema_descr = current.metadata.file_metadata().schema_descr();
    let projection = ProjectionMask::leaves(schema_descr, plan.leaf_columns.iter().copied());
    let mut builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|error| format!("Could not prepare Parquet data preview: {error}"))?
        .with_projection(projection)
        .with_offset(reader_offset)
        .with_limit(reader_limit)
        .with_batch_size(limit.max(1));
    if let Some(row_groups) = plan.row_groups.clone() {
        builder = builder.with_row_groups(row_groups);
    }
    let mut reader = builder
        .build()
        .map_err(|error| format!("Could not build Parquet data preview reader: {error}"))?;

    let arrow_schema = reader.schema();
    let columns = arrow_schema
        .fields()
        .iter()
        .map(|field| PreviewColumn {
            name: field.name().clone(),
            data_type: field.data_type().to_string(),
        })
        .collect::<Vec<_>>();
    let Some(mut budget) = preview_metadata_budget(&columns)? else {
        ensure_unchanged(current)?;
        return Ok(ParquetDataPreview::Unavailable {
            evidence_origin: "native",
            code: "previewMetadataBudgetExceeded",
            message: format!(
                "The projected Arrow column metadata exceeds the {MAX_PREVIEW_RESPONSE_BYTES}-byte inline preview response budget. Select a narrower field or Column Chunk."
            ),
            warnings: plan.warnings,
        });
    };
    let mut rows = Vec::with_capacity(reader_limit);
    let mut row_group_ordinals = Vec::with_capacity(reader_limit);
    let planned_row_group_ordinals = preview_row_group_ordinals(
        &current.metadata,
        plan.source_row_group,
        start,
        reader_limit,
    )?;
    let mut byte_limited = false;

    'batches: for batch in &mut reader {
        let batch =
            batch.map_err(|error| format!("Could not read Parquet data preview: {error}"))?;
        for row_index in 0..batch.num_rows() {
            let mut row = Vec::with_capacity(batch.num_columns());
            for column in batch.columns() {
                if column.is_null(row_index) {
                    row.push(Value::Null);
                } else {
                    let value =
                        array_value_to_string(column.as_ref(), row_index).map_err(|error| {
                            format!("Could not format Parquet preview value: {error}")
                        })?;
                    let value = truncate_chars(value, MAX_PREVIEW_CELL_CHARS);
                    row.push(Value::String(value));
                }
            }
            let row_bytes = serde_json::to_vec(&row)
                .map_err(|error| format!("Could not size Parquet preview row: {error}"))?
                .len()
                .saturating_add(1);
            let row_group_ordinal =
                *planned_row_group_ordinals.get(rows.len()).ok_or_else(|| {
                    "Could not map a retained Parquet preview row to its Row Group".to_string()
                })?;
            let row_group_bytes = serde_json::to_vec(&row_group_ordinal)
                .map_err(|error| format!("Could not size Parquet Row Group evidence: {error}"))?
                .len()
                .saturating_add(1);
            let retained_bytes = row_bytes.saturating_add(row_group_bytes);
            if budget.saturating_add(retained_bytes) > MAX_PREVIEW_RESPONSE_BYTES {
                byte_limited = true;
                break 'batches;
            }
            budget = budget.saturating_add(retained_bytes);
            rows.push(row);
            row_group_ordinals.push(row_group_ordinal);
        }
    }

    ensure_unchanged(current)?;
    Ok(ParquetDataPreview::Rows {
        evidence_origin: "native",
        semantics: plan.semantics,
        offset: usize::try_from(start).unwrap_or(usize::MAX),
        limit,
        total: plan.scope_rows,
        columns,
        rows,
        row_group_ordinals,
        captured_leaf_columns: plan.captured_leaf_columns,
        total_leaf_columns: plan.total_leaf_columns,
        byte_limited,
        row_range_source: plan.row_range_source,
        warnings: plan.warnings,
    })
}

fn preview_row_group_ordinals(
    metadata: &ParquetMetaData,
    source_row_group: Option<usize>,
    start: u64,
    count: usize,
) -> CommandResult<Vec<usize>> {
    if let Some(row_group) = source_row_group {
        row_group_metadata(metadata, row_group)?;
        return Ok(vec![row_group; count]);
    }
    if count == 0 {
        return Ok(Vec::new());
    }

    let count = u64::try_from(count)
        .map_err(|_| "The requested Row Group evidence window is too large".to_string())?;
    let end = start
        .checked_add(count)
        .ok_or_else(|| "The requested Row Group evidence window overflows".to_string())?;
    let mut cursor = 0_u64;
    let mut ordinals = Vec::with_capacity(usize::try_from(count).unwrap_or(0));
    for (ordinal, group) in metadata.row_groups().iter().enumerate() {
        let group_end = cursor.saturating_add(nonnegative_i64(group.num_rows()));
        let overlap_start = start.max(cursor);
        let overlap_end = end.min(group_end);
        if overlap_start < overlap_end {
            let overlap = usize::try_from(overlap_end - overlap_start).map_err(|_| {
                "The retained Row Group evidence window is too large for this platform".to_string()
            })?;
            ordinals.extend(std::iter::repeat_n(ordinal, overlap));
        }
        cursor = group_end;
        if cursor >= end {
            break;
        }
    }
    if ordinals.len() != usize::try_from(count).unwrap_or(usize::MAX) {
        return Err(
            "Parquet footer row counts could not map every preview row to a Row Group".to_string(),
        );
    }
    Ok(ordinals)
}

fn preview_metadata_budget(columns: &[PreviewColumn]) -> CommandResult<Option<usize>> {
    let serialized_bytes = serde_json::to_vec(columns)
        .map_err(|error| format!("Could not size Parquet preview column metadata: {error}"))?
        .len();
    let used = PREVIEW_RESPONSE_RESERVE_BYTES.saturating_add(serialized_bytes);
    Ok((used <= MAX_PREVIEW_RESPONSE_BYTES).then_some(used))
}

enum PreviewPlanOutcome {
    Readable(PreviewReadPlan),
    Unavailable {
        code: &'static str,
        message: String,
        warnings: Vec<String>,
    },
}

fn build_preview_plan(
    current: &ParquetSubject,
    scope: &ParquetPreviewScope,
) -> CommandResult<PreviewPlanOutcome> {
    let metadata = current.metadata.as_ref();
    let schema = metadata.file_metadata().schema_descr();
    let all_leaf_columns = (0..schema.num_columns()).collect::<Vec<_>>();
    let file_rows = nonnegative_i64(metadata.file_metadata().num_rows());

    let plan = match scope {
        ParquetPreviewScope::File => PreviewReadPlan::whole_file(
            bounded_leaf_columns(&all_leaf_columns),
            all_leaf_columns.len(),
            file_rows,
            PreviewSemantics::LogicalRows,
        ),
        ParquetPreviewScope::SchemaField { field_path } => {
            let field_path = field_path.trim();
            if field_path.is_empty() {
                return Err("Schema field path is empty".to_string());
            }
            if field_path
                .chars()
                .take(MAX_SCHEMA_FIELD_PATH_CHARS + 1)
                .count()
                > MAX_SCHEMA_FIELD_PATH_CHARS
            {
                return Err(format!(
                    "Schema field path exceeds the {MAX_SCHEMA_FIELD_PATH_CHARS}-character inspection limit"
                ));
            }
            let matching = schema
                .columns()
                .iter()
                .enumerate()
                .filter_map(|(ordinal, descriptor)| {
                    let path = descriptor.path().string();
                    (path == field_path || path.starts_with(&format!("{field_path}.")))
                        .then_some(ordinal)
                })
                .collect::<Vec<_>>();
            if matching.is_empty() {
                return Err(format!(
                    "Schema field path `{field_path}` does not exist in this file"
                ));
            }
            PreviewReadPlan::whole_file(
                bounded_leaf_columns(&matching),
                matching.len(),
                file_rows,
                PreviewSemantics::LogicalRows,
            )
        }
        ParquetPreviewScope::RowGroup { row_group } => {
            let group = row_group_metadata(metadata, *row_group)?;
            PreviewReadPlan {
                row_groups: Some(vec![*row_group]),
                source_row_group: Some(*row_group),
                leaf_columns: bounded_leaf_columns(&all_leaf_columns),
                captured_leaf_columns: all_leaf_columns.len().min(MAX_PREVIEW_LEAF_COLUMNS),
                total_leaf_columns: all_leaf_columns.len(),
                scope_first_row: 0,
                scope_rows: nonnegative_i64(group.num_rows()),
                semantics: PreviewSemantics::LogicalRows,
                row_range_source: None,
                warnings: leaf_projection_warnings(all_leaf_columns.len()),
            }
        }
        ParquetPreviewScope::ColumnChunk { row_group, column } => {
            let group = row_group_metadata(metadata, *row_group)?;
            let chunk = column_chunk_metadata(group, *row_group, *column)?;
            reject_external_column_chunk(chunk, *row_group, *column)?;
            PreviewReadPlan {
                row_groups: Some(vec![*row_group]),
                source_row_group: Some(*row_group),
                leaf_columns: vec![*column],
                captured_leaf_columns: 1,
                total_leaf_columns: 1,
                scope_first_row: 0,
                scope_rows: nonnegative_i64(group.num_rows()),
                semantics: PreviewSemantics::ColumnValues,
                row_range_source: None,
                warnings: Vec::new(),
            }
        }
        ParquetPreviewScope::Page {
            row_group,
            column,
            page,
        } => {
            let group = row_group_metadata(metadata, *row_group)?;
            let chunk = column_chunk_metadata(group, *row_group, *column)?;
            reject_external_column_chunk(chunk, *row_group, *column)?;
            let (pages, warnings) = scan_column_chunk_pages(current, *row_group, *column)?;
            let selected = pages.get(*page).ok_or_else(|| {
                format!(
                    "Physical page {page} does not exist in row group {row_group}, column {column} (column chunk has {} pages)",
                    pages.len()
                )
            })?;
            if !selected.preview_available {
                return Ok(PreviewPlanOutcome::Unavailable {
                    code: if matches!(
                        selected.kind,
                        ParquetPageKind::Dictionary
                            | ParquetPageKind::Index
                            | ParquetPageKind::Unknown
                    ) {
                        "pageNotData"
                    } else {
                        "rowRangeUnavailable"
                    },
                    message: selected
                        .preview_unavailable_reason
                        .clone()
                        .unwrap_or_else(|| {
                            "This physical Page does not expose a trustworthy logical row range."
                                .to_string()
                        }),
                    warnings,
                });
            }
            PreviewReadPlan {
                row_groups: Some(vec![*row_group]),
                source_row_group: Some(*row_group),
                leaf_columns: vec![*column],
                captured_leaf_columns: 1,
                total_leaf_columns: 1,
                scope_first_row: selected.first_row_index.unwrap_or(0),
                scope_rows: selected.row_count.unwrap_or(0),
                semantics: PreviewSemantics::PageRows,
                row_range_source: Some(selected.row_range_source),
                warnings,
            }
        }
    };
    Ok(PreviewPlanOutcome::Readable(plan))
}

impl PreviewReadPlan {
    fn whole_file(
        leaf_columns: Vec<usize>,
        total_leaf_columns: usize,
        rows: u64,
        semantics: PreviewSemantics,
    ) -> Self {
        Self {
            row_groups: None,
            source_row_group: None,
            captured_leaf_columns: leaf_columns.len(),
            leaf_columns,
            total_leaf_columns,
            scope_first_row: 0,
            scope_rows: rows,
            semantics,
            row_range_source: None,
            warnings: leaf_projection_warnings(total_leaf_columns),
        }
    }
}

fn bounded_leaf_columns(columns: &[usize]) -> Vec<usize> {
    columns
        .iter()
        .copied()
        .take(MAX_PREVIEW_LEAF_COLUMNS)
        .collect()
}

fn leaf_projection_warnings(total_leaf_columns: usize) -> Vec<String> {
    if total_leaf_columns > MAX_PREVIEW_LEAF_COLUMNS {
        vec![format!(
            "Preview includes the first {MAX_PREVIEW_LEAF_COLUMNS} of {total_leaf_columns} Parquet leaf columns."
        )]
    } else {
        Vec::new()
    }
}

#[allow(deprecated)]
fn scan_column_chunk_pages(
    current: &ParquetSubject,
    row_group: usize,
    column: usize,
) -> CommandResult<(Vec<ParquetPage>, Vec<String>)> {
    let metadata = current.metadata.as_ref();
    let group = row_group_metadata(metadata, row_group)?;
    let chunk = column_chunk_metadata(group, row_group, column)?;
    reject_external_column_chunk(chunk, row_group, column)?;

    let chunk_start = u64::try_from(
        chunk
            .dictionary_page_offset()
            .unwrap_or_else(|| chunk.data_page_offset()),
    )
    .map_err(|_| {
        format!("Column chunk {column} in row group {row_group} has a negative page offset")
    })?;
    let chunk_bytes = u64::try_from(chunk.compressed_size()).map_err(|_| {
        format!("Column chunk {column} in row group {row_group} has a negative compressed size")
    })?;
    let chunk_end = chunk_start.checked_add(chunk_bytes).ok_or_else(|| {
        format!("Column chunk {column} in row group {row_group} has an overflowing byte range")
    })?;
    if chunk_end > current.stamp.bytes {
        return Err(format!(
            "Column chunk {column} in row group {row_group} extends beyond the selected file"
        ));
    }

    let offset_index_declared = chunk.offset_index_offset().is_some();
    let loaded_locations = if offset_index_declared {
        metadata
            .offset_index()
            .and_then(|groups| groups.get(row_group))
            .and_then(|columns| columns.get(column))
            .map(|index| index.page_locations().as_slice())
    } else {
        None
    };
    let mut warnings = BoundedWarnings::default();
    if offset_index_declared && loaded_locations.is_none() {
        warnings.push(
            "The footer declares an Offset Index, but it was not retained in this Session; Page row ranges fall back to page-header evidence where possible."
                .to_string(),
        );
    }

    let mut file = File::open(&current.path).map_err(|error| {
        format!("Could not open selected Parquet file for Page inspection: {error}")
    })?;
    let mut pages = Vec::new();
    let mut position = chunk_start;
    let mut data_page_ordinal = 0_usize;
    let mut derived_first_row = Some(0_u64);
    let flat_column = chunk.column_descr().max_rep_level() == 0;
    let row_group_rows = nonnegative_i64(group.num_rows());

    while position < chunk_end {
        if pages.len() >= MAX_PHYSICAL_PAGES_PER_COLUMN_CHUNK {
            return Err(format!(
                "Column chunk {column} in row group {row_group} exceeds the {MAX_PHYSICAL_PAGES_PER_COLUMN_CHUNK}-Page inspection limit"
            ));
        }
        let (header_bytes, header) = read_page_header(&mut file, position)?;
        let compressed_bytes = u64::try_from(header.compressed_page_size).map_err(|_| {
            format!(
                "Physical page {} in row group {row_group}, column {column} has a negative compressed size",
                pages.len()
            )
        })?;
        let uncompressed_bytes = u64::try_from(header.uncompressed_page_size).map_err(|_| {
            format!(
                "Physical page {} in row group {row_group}, column {column} has a negative uncompressed size",
                pages.len()
            )
        })?;
        let next = position
            .checked_add(header_bytes)
            .and_then(|offset| offset.checked_add(compressed_bytes))
            .ok_or_else(|| "Parquet Page byte range overflowed".to_string())?;
        if next <= position || next > chunk_end {
            return Err(format!(
                "Physical page {} in row group {row_group}, column {column} has a byte range outside its Column Chunk",
                pages.len()
            ));
        }

        let kind = page_kind(&header);
        let is_data_page = matches!(
            kind,
            ParquetPageKind::DataPageV1 | ParquetPageKind::DataPageV2
        );
        let current_data_ordinal = is_data_page.then_some(data_page_ordinal);
        let (encoding, num_values, num_rows, num_nulls) = page_header_values(&header, kind);

        let mut first_row_index = None;
        let mut row_count = None;
        let mut row_range_source = RowRangeSource::Unknown;

        if is_data_page {
            if let Some(locations) = loaded_locations
                && let Some(location) = locations.get(data_page_ordinal)
            {
                if u64::try_from(location.offset).ok() == Some(position) {
                    let first = u64::try_from(location.first_row_index).map_err(|_| {
                            format!(
                                "Offset Index for row group {row_group}, column {column}, data page {data_page_ordinal} has a negative first row"
                            )
                        })?;
                    let end = locations
                            .get(data_page_ordinal + 1)
                            .map(|next| u64::try_from(next.first_row_index))
                            .transpose()
                            .map_err(|_| {
                                format!(
                                    "Offset Index for row group {row_group}, column {column} has a negative first row"
                                )
                            })?
                            .unwrap_or(row_group_rows);
                    if end < first || end > row_group_rows {
                        return Err(format!(
                            "Offset Index for row group {row_group}, column {column}, data page {data_page_ordinal} has an invalid row range"
                        ));
                    }
                    first_row_index = Some(first);
                    row_count = Some(end - first);
                    row_range_source = RowRangeSource::OffsetIndex;
                } else {
                    warnings.push(format!(
                        "Offset Index location for data page {data_page_ordinal} does not match its scanned Page offset."
                    ));
                }
            }

            if first_row_index.is_none() {
                let header_row_count = match kind {
                    ParquetPageKind::DataPageV2 => num_rows,
                    ParquetPageKind::DataPageV1 if flat_column => num_values,
                    _ => None,
                };
                if let (Some(first), Some(count)) = (derived_first_row, header_row_count)
                    && first.saturating_add(count) <= row_group_rows
                {
                    first_row_index = Some(first);
                    row_count = Some(count);
                    row_range_source = if matches!(kind, ParquetPageKind::DataPageV2) {
                        RowRangeSource::PageHeader
                    } else {
                        RowRangeSource::FlatValueCount
                    };
                }
            }

            derived_first_row = match (first_row_index, row_count) {
                (Some(first), Some(count)) => first.checked_add(count),
                _ => None,
            };
            data_page_ordinal += 1;
        }

        let preview_available = is_data_page && first_row_index.is_some() && row_count.is_some();
        let preview_unavailable_reason = if preview_available {
            None
        } else if !is_data_page {
            Some(
                match kind {
                    ParquetPageKind::Dictionary => {
                        "Dictionary Pages encode a lookup table, not a logical row window."
                    }
                    ParquetPageKind::Index => {
                        "Index Pages are physical index evidence, not logical row data."
                    }
                    _ => "This Page kind is not a supported logical data preview.",
                }
                .to_string(),
            )
        } else {
            Some(
                "This Data Page has no trustworthy row range. Nested/repeated Data Page V1 values cannot be mapped to rows without a loaded Offset Index."
                    .to_string(),
            )
        };

        pages.push(ParquetPage {
            row_group,
            column,
            ordinal: pages.len(),
            data_page_ordinal: current_data_ordinal,
            kind,
            encoding,
            offset: position,
            header_bytes,
            compressed_bytes,
            uncompressed_bytes,
            num_values,
            num_rows,
            num_nulls,
            first_row_index,
            row_count,
            row_range_source,
            preview_available,
            preview_unavailable_reason,
        });
        position = next;
    }

    if let Some(locations) = loaded_locations
        && locations.len() != data_page_ordinal
    {
        warnings.push(format!(
            "Offset Index describes {} data pages, while the Column Chunk scan found {data_page_ordinal}.",
            locations.len()
        ));
    }
    Ok((pages, warnings.finish()))
}

fn row_group_metadata(
    metadata: &ParquetMetaData,
    row_group: usize,
) -> CommandResult<&datafusion::parquet::file::metadata::RowGroupMetaData> {
    metadata.row_groups().get(row_group).ok_or_else(|| {
        format!(
            "Row group {row_group} does not exist (file has {} row groups)",
            metadata.num_row_groups()
        )
    })
}

fn column_chunk_metadata(
    group: &datafusion::parquet::file::metadata::RowGroupMetaData,
    row_group: usize,
    column: usize,
) -> CommandResult<&ColumnChunkMetaData> {
    group.columns().get(column).ok_or_else(|| {
        format!(
            "Column chunk {column} does not exist in row group {row_group} (row group has {} columns)",
            group.num_columns()
        )
    })
}

fn reject_external_column_chunk(
    chunk: &ColumnChunkMetaData,
    row_group: usize,
    column: usize,
) -> CommandResult<()> {
    if let Some(path) = chunk.file_path() {
        return Err(format!(
            "Column chunk {column} in row group {row_group} references external file `{path}`; external Column Chunk files are not followed by this prototype"
        ));
    }
    Ok(())
}

#[allow(deprecated)]
fn read_page_header(file: &mut File, offset: u64) -> CommandResult<(u64, PageHeader)> {
    file.seek(SeekFrom::Start(offset)).map_err(|error| {
        format!("Could not seek to Parquet Page header at byte {offset}: {error}")
    })?;
    let limited = file.take(MAX_PAGE_HEADER_BYTES);
    let mut tracked = CountingRead {
        inner: limited,
        bytes: 0,
    };
    let mut protocol = TCompactInputProtocol::new(&mut tracked);
    let header = PageHeader::read_from_in_protocol(&mut protocol).map_err(|error| {
        format!(
            "Could not decode Parquet Page header at byte {offset} within the {MAX_PAGE_HEADER_BYTES}-byte header limit: {error}"
        )
    })?;
    drop(protocol);
    if tracked.bytes == 0 || tracked.bytes > MAX_PAGE_HEADER_BYTES {
        return Err(format!(
            "Parquet Page header at byte {offset} exceeds the {MAX_PAGE_HEADER_BYTES}-byte header limit"
        ));
    }
    Ok((tracked.bytes, header))
}

struct CountingRead<R> {
    inner: R,
    bytes: u64,
}

impl<R: Read> Read for CountingRead<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.bytes = self.bytes.saturating_add(read as u64);
        Ok(read)
    }
}

#[allow(deprecated)]
fn page_kind(header: &PageHeader) -> ParquetPageKind {
    match header.type_ {
        PageType::DICTIONARY_PAGE => ParquetPageKind::Dictionary,
        PageType::DATA_PAGE => ParquetPageKind::DataPageV1,
        PageType::DATA_PAGE_V2 => ParquetPageKind::DataPageV2,
        PageType::INDEX_PAGE => ParquetPageKind::Index,
        _ => ParquetPageKind::Unknown,
    }
}

#[allow(deprecated)]
fn page_header_values(
    header: &PageHeader,
    kind: ParquetPageKind,
) -> (Option<String>, Option<u64>, Option<u64>, Option<u64>) {
    match kind {
        ParquetPageKind::Dictionary => header
            .dictionary_page_header
            .as_ref()
            .map(|value| {
                (
                    Some(encoding_name(value.encoding.0).to_string()),
                    nonnegative_i32(value.num_values),
                    None,
                    None,
                )
            })
            .unwrap_or((None, None, None, None)),
        ParquetPageKind::DataPageV1 => header
            .data_page_header
            .as_ref()
            .map(|value| {
                (
                    Some(encoding_name(value.encoding.0).to_string()),
                    nonnegative_i32(value.num_values),
                    None,
                    None,
                )
            })
            .unwrap_or((None, None, None, None)),
        ParquetPageKind::DataPageV2 => header
            .data_page_header_v2
            .as_ref()
            .map(|value| {
                (
                    Some(encoding_name(value.encoding.0).to_string()),
                    nonnegative_i32(value.num_values),
                    nonnegative_i32(value.num_rows),
                    nonnegative_i32(value.num_nulls),
                )
            })
            .unwrap_or((None, None, None, None)),
        ParquetPageKind::Index | ParquetPageKind::Unknown => (None, None, None, None),
    }
}

fn encoding_name(encoding: i32) -> &'static str {
    match encoding {
        0 => "PLAIN",
        2 => "PLAIN_DICTIONARY",
        3 => "RLE",
        4 => "BIT_PACKED",
        5 => "DELTA_BINARY_PACKED",
        6 => "DELTA_LENGTH_BYTE_ARRAY",
        7 => "DELTA_BYTE_ARRAY",
        8 => "RLE_DICTIONARY",
        9 => "BYTE_STREAM_SPLIT",
        _ => "UNKNOWN",
    }
}

fn metadata_limit(requested: usize) -> usize {
    if requested == 0 {
        DEFAULT_PAGE_METADATA_LIMIT
    } else {
        requested.min(MAX_PAGE_METADATA_LIMIT)
    }
}

fn preview_limit(requested: usize) -> usize {
    if requested == 0 {
        DEFAULT_PREVIEW_LIMIT
    } else {
        requested.min(MAX_PREVIEW_LIMIT)
    }
}

fn nonnegative_i64(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn nonnegative_i32(value: i32) -> Option<u64> {
    u64::try_from(value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_warnings_are_deduplicated_and_bounded_with_an_omission_summary() {
        let mut warnings = BoundedWarnings::default();
        warnings.push("same warning");
        warnings.push("same warning");
        for ordinal in 0..100 {
            warnings.push(format!("warning {ordinal}"));
        }
        let warnings = warnings.finish();

        assert_eq!(warnings.len(), MAX_PAGE_WARNINGS);
        assert_eq!(
            warnings
                .iter()
                .filter(|warning| warning.as_str() == "same warning")
                .count(),
            1
        );
        assert!(warnings.last().unwrap().contains("omitted"));
    }

    #[test]
    fn oversized_arrow_column_metadata_cannot_enter_a_preview_response() {
        let small = vec![PreviewColumn {
            name: "value".to_string(),
            data_type: "Utf8".to_string(),
        }];
        assert!(preview_metadata_budget(&small).unwrap().is_some());

        let oversized = vec![PreviewColumn {
            name: "x".repeat(MAX_PREVIEW_RESPONSE_BYTES),
            data_type: "Utf8".to_string(),
        }];
        assert!(preview_metadata_budget(&oversized).unwrap().is_none());
    }
}
