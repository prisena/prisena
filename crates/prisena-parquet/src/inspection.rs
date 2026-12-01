//! Revision-bound Parquet structure and inline-data inspection.
//!
//! This module deliberately stays below the query/run seam. It reads one
//! already-authorized inspection session, validates every structural ordinal,
//! and returns bounded native evidence without creating a DataFusion Run or
//! Plan artifact.

use std::collections::{BTreeSet, VecDeque};
use std::convert::Infallible;
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::sync::Arc;

use datafusion::arrow::array::RecordBatchReader;
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::parquet::arrow::ProjectionMask;
use datafusion::parquet::arrow::arrow_reader::{
    ArrowReaderMetadata, ArrowReaderOptions, ParquetRecordBatchReaderBuilder,
};
use datafusion::parquet::arrow::async_reader::{AsyncFileReader, ParquetRecordBatchStreamBuilder};
use datafusion::parquet::basic::{CompressionCodec, Encoding};
use datafusion::parquet::column::page::{Page, PageMetadata, PageReader};
use datafusion::parquet::column::reader::{ColumnReader, get_column_reader};
use datafusion::parquet::errors::Result as ParquetResult;
use datafusion::parquet::file::metadata::{ColumnChunkMetaData, ParquetMetaData};
use datafusion::parquet::file::page_index::offset_index::PageLocation;
use datafusion::parquet::file::reader::{ChunkReader, Length};
use datafusion::parquet::file::serialized_reader::SerializedPageReader;
use futures::future::BoxFuture;
use futures::{FutureExt, StreamExt, TryStreamExt};
use polars_parquet_format::{PageHeader, PageType};
use prisena_parquet_admission::{HybridError, walk_dictionary_indices};
use serde::{Deserialize, Serialize};

use prisena_model::document::{BYTE_WINDOW_BYTES, byte_window_length, hex_of};
use prisena_model::{CommandResult, DataTypeFamily, truncate_chars};

use bytes::BytesMut;

use crate::capture::{CaptureFile, RequiredRetention};
use crate::contained::{contained, contained_async};
use crate::page_header::{FieldsGap, PageHeaderFields};
use crate::{
    ParquetOpenBudget, ParquetRandomAccess, ParquetSubject, ensure_unchanged,
    parquet_physical_family, read_random_access_range,
};

const DEFAULT_PAGE_METADATA_LIMIT: usize = 100;
const MAX_PAGE_METADATA_LIMIT: usize = 500;
const MAX_PAGE_WARNINGS: usize = 16;

const MAX_PAGE_DETAIL_PREFIX_BYTES: usize = 64;
const MAX_PAGE_DETAIL_PAYLOAD_BYTES: u64 = 8 * 1_024 * 1_024;
const MAX_PAGE_DETAIL_VALUES: u64 = 100_000;
const MAX_PAGE_DETAIL_ENTRIES: usize = 100;
const MAX_PAGE_DETAIL_VALUE_DISPLAY_CHARS: usize = 512;
/// Largest single source read of a remote Page-header scan: a block of small
/// Pages read whole, or one continuation step of a long header.
const RANDOM_ACCESS_PAGE_SCAN_BLOCK_BYTES: u64 = 1_024 * 1_024;
/// Bytes read at an uncached Page header whose Page is large. Headers are
/// usually far smaller; a longer header continues up to the Open's
/// Page-header budget, so this window bounds only the bytes read ahead.
const RANDOM_ACCESS_PAGE_HEADER_WINDOW_BYTES: u64 = 16 * 1_024;
/// A Page whose header and body fit in this many bytes is read whole inside a
/// coalesced block. It equals the remote Open allowance's bytes per request
/// (512 MiB over 8,192 requests), so merging a small Page never costs more
/// source bytes than the request it saves.
const RANDOM_ACCESS_PAGE_COALESCE_BYTES: u64 = 64 * 1_024;
/// Most Column Chunks a remote Open scans at once, whatever its source declares.
const MAX_RANDOM_ACCESS_PAGE_SCANS: usize = 8;

const DEFAULT_PREVIEW_LIMIT: usize = 50;
const MAX_PREVIEW_LIMIT: usize = 100;
const MAX_PREVIEW_LEAF_COLUMNS: usize = 64;
/// Top-level string and binary Preview cells are truncated to this many
/// characters (bytes for binary) by the composing Worker's result retention.
pub const PREVIEW_CELL_CHARACTERS: usize = 4_096;
const MAX_SCHEMA_FIELD_PATH_CHARS: usize = 4_096;
/// The encoded inline Preview response budget (header plus Arrow IPC rows)
/// the composing Worker retains rows under.
pub const PREVIEW_RESPONSE_BYTES: usize = 2 * 1_024 * 1_024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ParquetPreviewScope {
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
pub struct ParquetPagePage {
    pub status: &'static str,
    pub row_group: usize,
    pub column: usize,
    pub offset: usize,
    pub limit: usize,
    pub total: usize,
    pub items: Vec<ParquetPage>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParquetPage {
    pub row_group: usize,
    pub column: usize,
    pub ordinal: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_page_ordinal: Option<usize>,
    pub kind: ParquetPageKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    pub offset: u64,
    pub header_bytes: u64,
    pub compressed_bytes: u64,
    pub uncompressed_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_values: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_rows: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_nulls: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_row_index: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_count: Option<u64>,
    pub row_range_source: RowRangeSource,
    pub preview_available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_unavailable_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ParquetPageInventory {
    pages: Vec<ParquetPage>,
    warnings: Vec<String>,
}

/// One retained physical Page reduced to the readings a zero-I/O projection
/// needs.
///
/// The Page representation itself stays private to this module, so a projection
/// borrows evidence rather than starting to reproduce Page semantics of its own.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ParquetPageFacts {
    /// The same physical ordinal `get_parquet_pages` and Page Detail address.
    pub(crate) ordinal: usize,
    pub(crate) dictionary: bool,
    pub(crate) compressed_bytes: u64,
    pub(crate) num_values: Option<u64>,
    pub(crate) num_rows: Option<u64>,
}

impl ParquetPageInventory {
    pub(crate) fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// The retained Pages in physical order, for the `pages` SQL table.
    pub(crate) fn pages(&self) -> &[ParquetPage] {
        &self.pages
    }

    pub(crate) fn page_facts(&self) -> impl ExactSizeIterator<Item = ParquetPageFacts> {
        self.pages.iter().map(|page| ParquetPageFacts {
            ordinal: page.ordinal,
            dictionary: matches!(page.kind, ParquetPageKind::Dictionary),
            compressed_bytes: page.compressed_bytes,
            num_values: page.num_values,
            num_rows: page.num_rows,
        })
    }
}

pub(crate) struct CapturedPageInventories {
    pub(crate) inventories: Vec<Vec<ParquetPageInventory>>,
    pub(crate) header_bytes: u64,
}

/// One fixed, bounded inspection snapshot of a physical Parquet Page.
///
/// The caller names only revision-scoped structural ordinals. File offsets and
/// byte ranges are evidence returned by this module and are never inputs.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParquetPageDetail {
    pub evidence_origin: &'static str,
    pub row_group: usize,
    pub column: usize,
    pub page: usize,
    pub column_path: String,
    pub physical_type: String,
    /// The family of `physical_type`, so the Page view draws its mark from a
    /// fact rather than from the label.
    pub physical_type_family: DataTypeFamily,
    pub max_definition_level: i16,
    pub max_repetition_level: i16,
    pub header: PageDetailHeader,
    pub storage: PageStorageEvidence,
    pub layout: PagePayloadLayout,
    /// The codec-decoded payload the layout's sections partition: its
    /// length and first window (ADR-0178), or why it was not decoded.
    pub decoded_payload: PageDecodedPayload,
    pub decoded_entries: PageDecodedEntries,
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageDetailHeader {
    pub kind: ParquetPageKind,
    pub file_offset: u64,
    pub header_bytes: u64,
    pub compressed_bytes: u64,
    pub uncompressed_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crc: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_encoding: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definition_level_encoding: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repetition_level_encoding: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_values: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_rows: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_nulls: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dictionary_sorted: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub v2_values_compressed: Option<bool>,
    /// Where the decoder read each header field from the first window's
    /// header bytes, or why that is not stated (ADR-0178).
    pub fields: PageHeaderFields,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageStorageEvidence {
    pub codec: String,
    pub compression_applied: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compression_ratio: Option<f64>,
    /// The Page's first bytes as the file stores them, from its header's
    /// first byte: one byte-view window (ADR-0178), or the whole Page when
    /// it is shorter.
    pub on_disk_first_window: Vec<u8>,
}

/// A physical Page's codec-decoded payload, as Page Detail decoded it: the
/// payload's length and its first byte-view window, or why it was not
/// decoded. Its offsets are the payload's own, never the file's.
#[derive(Debug, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PageDecodedPayload {
    Available { length: u64, first_window: Vec<u8> },
    Unavailable { message: String },
}

/// Which of a physical Page's byte views a window is read from (ADR-0178):
/// its bytes as the file stores them, from its header's first byte through
/// its stored payload's last, or its codec-decoded payload.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ParquetPageByteView {
    Stored,
    Decoded,
}

/// One window of a physical Page's byte view and the whole view's length.
#[derive(Debug)]
pub struct ParquetPageWindow {
    pub length: u64,
    pub bytes: bytes::Bytes,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PagePayloadLayout {
    pub sections: Vec<PagePayloadSection>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PagePayloadSectionKind {
    RepetitionLevels,
    DefinitionLevels,
    EncodedValues,
    DictionaryValues,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PagePayloadSection {
    pub kind: PagePayloadSectionKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    pub decompressed_offset: u64,
    pub byte_length: u64,
    pub encoded_prefix_hex: String,
    pub sampled_bytes: usize,
    pub sample_truncated: bool,
}

#[derive(Debug, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PageDecodedEntries {
    Available {
        total: u64,
        items: Vec<PageDecodedEntry>,
        truncated: bool,
        byte_limited: bool,
        /// Whether the Page's value stream holds dictionary indices and, if
        /// it does, whether they were decoded onto `items`.
        dictionary_indices: PageDictionaryIndices,
    },
    Unavailable {
        code: &'static str,
        message: String,
    },
}

/// The dictionary indices a Data Page's own value stream encodes. Only a
/// `PLAIN_DICTIONARY` or `RLE_DICTIONARY` value encoding has them: one index
/// per present physical value, into its Column Chunk's dictionary Page.
#[derive(Debug, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PageDictionaryIndices {
    /// The Page's value encoding uses no dictionary, so no entry has an
    /// index, whatever earlier Pages of its Column Chunk used.
    NotEncoded,
    /// The value stream decoded as exactly one index below the dictionary's
    /// entry count for each present value, at this bit width.
    Decoded { bit_width: u8 },
    /// The value encoding names a dictionary, but its index stream was not
    /// decoded; no entry has an index.
    Unavailable { code: &'static str, message: String },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageDecodedEntry {
    pub position: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repetition_level: Option<i16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definition_level: Option<i16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub physical_value_ordinal: Option<u64>,
    /// The dictionary index this position's physical value consumed, decoded
    /// from the Page's value stream; never inferred from the decoded value or
    /// from `physical_value_ordinal`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dictionary_index: Option<u32>,
    pub physical_value_present: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decoded_physical_value: Option<String>,
    pub display_truncated: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ParquetPageKind {
    Dictionary,
    DataPageV1,
    DataPageV2,
    Index,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RowRangeSource {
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
pub enum ParquetDataPreview {
    /// The rows one Preview window read, in scope order, as Arrow batches.
    /// Positions hold one entry per read row; the composing Worker bounds
    /// the retained rows and trims them together.
    Rows {
        evidence_origin: &'static str,
        semantics: PreviewSemantics,
        offset: usize,
        limit: usize,
        total: u64,
        columns: Vec<PreviewColumn>,
        #[serde(skip)]
        schema: SchemaRef,
        #[serde(skip)]
        batches: Vec<RecordBatch>,
        row_group_ordinals: Vec<usize>,
        page_ordinals: Vec<Option<usize>>,
        page_row_offsets: Vec<Option<u64>>,
        captured_leaf_columns: usize,
        total_leaf_columns: usize,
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
pub enum PreviewSemantics {
    LogicalRows,
    ColumnValues,
    PageRows,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewColumn {
    name: String,
    #[serde(rename = "type")]
    data_type: String,
    /// The family of `data_type`, classified from the Arrow type rather than
    /// from the label, so no presentation seam has to parse the label.
    type_family: DataTypeFamily,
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
    page_ownership: PreviewPageOwnership,
    warnings: Vec<String>,
}

#[derive(Debug)]
enum PreviewPageOwnership {
    Unavailable,
    Fixed(usize),
    Ranges(Vec<PreviewPageRange>),
}

#[derive(Debug)]
struct PreviewPageRange {
    ordinal: usize,
    first_row_index: u64,
    row_end: u64,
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

pub fn get_parquet_pages(
    current: &ParquetSubject,
    row_group: usize,
    column: usize,
    offset: usize,
    requested_limit: usize,
) -> CommandResult<ParquetPagePage> {
    let inventory = cached_page_inventory(current, row_group, column)?;
    let pages = &inventory.pages;

    let total = pages.len();
    let limit = metadata_limit(requested_limit);
    let start = offset.min(total);
    let end = start.saturating_add(limit).min(total);
    Ok(ParquetPagePage {
        status: "available",
        row_group,
        column,
        offset: start,
        limit,
        total,
        items: pages[start..end].to_vec(),
        warnings: inventory.warnings.clone(),
    })
}

/// Inspect one physical Parquet Page without exposing byte-addressed reads.
///
/// The returned snapshot is deliberately fixed and bounded: byte samples retain
/// at most 64 bytes per section and decoded evidence retains at most 100 Page-
/// local level/value positions. Page Detail is structure evidence, not an
/// inline data Preview and not a Query Run.
pub fn inspect_parquet_page_detail(
    current: &ParquetSubject,
    row_group: usize,
    column: usize,
    page: usize,
) -> CommandResult<ParquetPageDetail> {
    contained("Page detail read", || {
        local_page_detail(current, row_group, column, page)
    })
}

fn local_page_detail(
    current: &ParquetSubject,
    row_group: usize,
    column: usize,
    page: usize,
) -> CommandResult<ParquetPageDetail> {
    ensure_unchanged(current)?;
    let metadata = current.metadata.as_ref();
    let group = row_group_metadata(metadata, row_group)?;
    let chunk = column_chunk_metadata(group, row_group, column)?;
    reject_external_column_chunk(chunk, row_group, column)?;
    let descriptor = metadata.file_metadata().schema_descr().column(column);
    let inventory = cached_page_inventory(current, row_group, column)?;
    let pages = &inventory.pages;
    let warnings = inventory.warnings.clone();
    let selected = pages.get(page).ok_or_else(|| {
        format!(
            "Physical page {page} does not exist in row group {row_group}, column {column} (column chunk has {} pages)",
            pages.len()
        )
    })?;
    let header_end = selected
        .offset
        .checked_add(selected.header_bytes)
        .filter(|end| *end <= current.stamp.bytes)
        .ok_or_else(|| "Parquet Page header range exceeds its retained file".to_owned())?;
    let (observed_header_bytes, raw_header) = read_page_header(
        &mut current.positional_file()?.reader(),
        selected.offset,
        header_end,
        selected.header_bytes,
    )?;
    if observed_header_bytes != selected.header_bytes || page_kind(&raw_header) != selected.kind {
        return Err(page_changed(page));
    }

    let first_window = read_page_first_window(current, selected)?;
    let fields = page_header_fields(&first_window, selected.header_bytes, &raw_header)
        .ok_or_else(|| page_changed(page))?;
    let header = page_detail_header(selected, &raw_header, fields);
    let storage = page_storage(chunk, selected, &header, first_window);
    let payload = page_detail_payload(
        current,
        group,
        chunk,
        descriptor.clone(),
        pages,
        selected,
        &raw_header,
    )?;

    ensure_unchanged(current)?;
    Ok(ParquetPageDetail {
        evidence_origin: "native",
        row_group,
        column,
        page,
        column_path: descriptor.path().string(),
        physical_type: format!("{:?}", descriptor.physical_type()),
        physical_type_family: parquet_physical_family(descriptor.physical_type()),
        max_definition_level: descriptor.max_def_level(),
        max_repetition_level: descriptor.max_rep_level(),
        header,
        storage,
        layout: payload.layout,
        decoded_payload: payload.decoded,
        decoded_entries: payload.entries,
        warnings,
    })
}

/// How a Page's payload is stored: its Column Chunk's codec, whether the
/// codec was applied to it (a Data Page V2 may store its values plain) and
/// its first bytes as the file holds them.
fn page_storage(
    chunk: &ColumnChunkMetaData,
    selected: &ParquetPage,
    header: &PageDetailHeader,
    on_disk_first_window: Vec<u8>,
) -> PageStorageEvidence {
    let v2_values_compressed = header.v2_values_compressed.unwrap_or(true);
    PageStorageEvidence {
        codec: format!("{:?}", chunk.compression_codec()),
        compression_applied: chunk.compression_codec() != CompressionCodec::UNCOMPRESSED
            && (!matches!(selected.kind, ParquetPageKind::DataPageV2) || v2_values_compressed),
        compression_ratio: (selected.compressed_bytes > 0)
            .then_some(selected.uncompressed_bytes as f64 / selected.compressed_bytes as f64),
        on_disk_first_window,
    }
}

/// Inspect one retained physical Page through a caller-owned guarded random
/// source. Structural ordinals resolve against the Open-time arena; byte
/// offsets remain private evidence and are never caller input.
pub async fn inspect_parquet_page_detail_from_random_access(
    current: &ParquetSubject,
    reader: Arc<dyn ParquetRandomAccess>,
    row_group: usize,
    column: usize,
    page: usize,
) -> CommandResult<ParquetPageDetail> {
    contained_async(
        "Page detail read",
        page_detail_from_random_access(current, reader, row_group, column, page),
    )
    .await
}

async fn page_detail_from_random_access(
    current: &ParquetSubject,
    reader: Arc<dyn ParquetRandomAccess>,
    row_group: usize,
    column: usize,
    page: usize,
) -> CommandResult<ParquetPageDetail> {
    let metadata = current.metadata.as_ref();
    let group = row_group_metadata(metadata, row_group)?;
    let chunk = column_chunk_metadata(group, row_group, column)?;
    reject_external_column_chunk(chunk, row_group, column)?;
    let descriptor = metadata.file_metadata().schema_descr().column(column);
    let inventory = cached_page_inventory(current, row_group, column)?;
    let pages = &inventory.pages;
    let warnings = inventory.warnings.clone();
    let selected = pages.get(page).ok_or_else(|| {
        format!(
            "Physical page {page} does not exist in row group {row_group}, column {column} (column chunk has {} pages)",
            pages.len()
        )
    })?;
    let header_end = selected
        .offset
        .checked_add(selected.header_bytes)
        .ok_or_else(|| "Parquet Page header range overflowed".to_owned())?;
    let (observed_header_bytes, raw_header) = read_page_header_from_random_access(
        reader.as_ref(),
        selected.offset,
        header_end,
        selected.header_bytes,
    )
    .await?;
    if observed_header_bytes != selected.header_bytes || page_kind(&raw_header) != selected.kind {
        return Err(page_changed(page));
    }

    let (start, length) = page_stored_extent(selected)?;
    let first_window = read_random_access_range(
        reader.as_ref(),
        start..start + length.min(BYTE_WINDOW_BYTES),
    )
    .await?
    .to_vec();
    let fields = page_header_fields(&first_window, selected.header_bytes, &raw_header)
        .ok_or_else(|| page_changed(page))?;
    let header = page_detail_header(selected, &raw_header, fields);
    let storage = page_storage(chunk, selected, &header, first_window);
    // A payload Page Detail does not decode is never read whole: a Page
    // larger than the decode limit stays within the read's range bounds.
    let payload = match undecoded_payload(selected) {
        Some(payload) => payload,
        None => {
            let loaded = read_supported_page_from_random_access(
                reader.as_ref(),
                current.stamp.bytes,
                group,
                chunk,
                pages,
                selected.ordinal,
                true,
            )
            .await;
            finish_page_detail_payload(descriptor.clone(), selected, &raw_header, loaded)?
        }
    };

    Ok(ParquetPageDetail {
        evidence_origin: "native",
        row_group,
        column,
        page,
        column_path: descriptor.path().string(),
        physical_type: format!("{:?}", descriptor.physical_type()),
        physical_type_family: parquet_physical_family(descriptor.physical_type()),
        max_definition_level: descriptor.max_def_level(),
        max_repetition_level: descriptor.max_rep_level(),
        header,
        storage,
        layout: payload.layout,
        decoded_payload: payload.decoded,
        decoded_entries: payload.entries,
        warnings,
    })
}

/// A retained Page's bytes as the file stores them: the file offset of its
/// header's first byte and how many bytes run from there through its stored
/// payload's last. Open admitted the range inside its Column Chunk; no
/// source read.
fn page_stored_extent(selected: &ParquetPage) -> CommandResult<(u64, u64)> {
    let length = selected
        .header_bytes
        .checked_add(selected.compressed_bytes)
        .ok_or_else(|| "Parquet Page stored length overflowed".to_owned())?;
    selected
        .offset
        .checked_add(length)
        .ok_or_else(|| "Parquet Page byte range overflowed".to_owned())?;
    Ok((selected.offset, length))
}

/// The file offset of a retained physical Page's first byte and how many
/// bytes the file stores for it, header and stored payload together: the
/// extent of its bytes as stored (ADR-0178). No source read.
pub fn parquet_page_stored_extent(
    current: &ParquetSubject,
    row_group: usize,
    column: usize,
    page: usize,
) -> CommandResult<(u64, u64)> {
    let inventory = cached_page_inventory(current, row_group, column)?;
    let selected = inventory.pages.get(page).ok_or_else(|| {
        format!("Physical page {page} does not exist in row group {row_group}, column {column}")
    })?;
    page_stored_extent(selected)
}

/// Read one window of a retained physical Page's byte view (ADR-0178):
/// its bytes as stored, from its header's first byte, or its codec-decoded
/// payload. The caller names structural ordinals and a window of the fixed
/// grid; the Page's file offsets come only from the retained inventory, so
/// no read leaves the Page. A decoded window decodes the Page's payload
/// again, within the Page Detail payload limit, and retains nothing after
/// it returns.
pub async fn read_parquet_page_window_from_random_access(
    current: &ParquetSubject,
    reader: Arc<dyn ParquetRandomAccess>,
    row_group: usize,
    column: usize,
    page: usize,
    view: ParquetPageByteView,
    window: u64,
) -> CommandResult<ParquetPageWindow> {
    contained_async(
        "Page bytes read",
        page_window_from_random_access(current, reader, row_group, column, page, view, window),
    )
    .await
}

async fn page_window_from_random_access(
    current: &ParquetSubject,
    reader: Arc<dyn ParquetRandomAccess>,
    row_group: usize,
    column: usize,
    page: usize,
    view: ParquetPageByteView,
    window: u64,
) -> CommandResult<ParquetPageWindow> {
    let metadata = current.metadata.as_ref();
    let group = row_group_metadata(metadata, row_group)?;
    let chunk = column_chunk_metadata(group, row_group, column)?;
    reject_external_column_chunk(chunk, row_group, column)?;
    let inventory = cached_page_inventory(current, row_group, column)?;
    let pages = &inventory.pages;
    let selected = pages.get(page).ok_or_else(|| {
        format!(
            "Physical page {page} does not exist in row group {row_group}, column {column} (column chunk has {} pages)",
            pages.len()
        )
    })?;
    let outside = |length: u64| {
        format!("Window {window} is outside this {length}-byte view of physical Page {page}")
    };
    match view {
        ParquetPageByteView::Stored => {
            let (start, length) = page_stored_extent(selected)?;
            let size = byte_window_length(length, window).ok_or_else(|| outside(length))?;
            let first = start + window * BYTE_WINDOW_BYTES;
            let bytes = read_random_access_range(reader.as_ref(), first..first + size).await?;
            Ok(ParquetPageWindow { length, bytes })
        }
        ParquetPageByteView::Decoded => {
            if let Some(undecoded) = undecoded_payload(selected) {
                let PageDecodedPayload::Unavailable { message } = undecoded.decoded else {
                    unreachable!("an undecoded payload states why");
                };
                return Err(message);
            }
            let (target, _, _) = read_supported_page_from_random_access(
                reader.as_ref(),
                current.stamp.bytes,
                group,
                chunk,
                pages,
                selected.ordinal,
                false,
            )
            .await?;
            let payload = target.buffer();
            let length = payload.len() as u64;
            let size = byte_window_length(length, window).ok_or_else(|| outside(length))?;
            let first = usize::try_from(window * BYTE_WINDOW_BYTES).map_err(|_| outside(length))?;
            let end = first + usize::try_from(size).map_err(|_| outside(length))?;
            Ok(ParquetPageWindow {
                length,
                bytes: payload.slice(first..end),
            })
        }
    }
}

fn page_changed(page: usize) -> String {
    format!("Physical page {page} changed while its Page Detail was being read")
}

/// A header's fields where the decoder reads them from the first window's
/// header bytes: bytes the detail read already holds, decoded again with no
/// source read. `None` when they are not the header read on its own, which
/// only a change between the two reads makes.
fn page_header_fields(
    first_window: &[u8],
    header_bytes: u64,
    checked: &PageHeader,
) -> Option<PageHeaderFields> {
    let Some(bytes) = usize::try_from(header_bytes)
        .ok()
        .and_then(|length| first_window.get(..length))
    else {
        return Some(PageHeaderFields::Unrecorded {
            message: "The header runs past the first window".into(),
        });
    };
    match crate::page_header::decode_fields(bytes) {
        Ok((header, fields)) if header == *checked => Some(PageHeaderFields::Recorded { fields }),
        Ok(_) | Err(FieldsGap::NotOneHeader) => None,
        Err(FieldsGap::Unstated(message)) => Some(PageHeaderFields::Unrecorded { message }),
    }
}

fn page_detail_header(
    selected: &ParquetPage,
    header: &PageHeader,
    fields: PageHeaderFields,
) -> PageDetailHeader {
    let mut detail = PageDetailHeader {
        kind: selected.kind,
        file_offset: selected.offset,
        header_bytes: selected.header_bytes,
        compressed_bytes: selected.compressed_bytes,
        uncompressed_bytes: selected.uncompressed_bytes,
        crc: header.crc.map(|value| value as u32),
        value_encoding: selected.encoding.clone(),
        definition_level_encoding: None,
        repetition_level_encoding: None,
        num_values: selected.num_values,
        num_rows: selected.num_rows,
        num_nulls: selected.num_nulls,
        dictionary_sorted: None,
        v2_values_compressed: None,
        fields,
    };
    match selected.kind {
        ParquetPageKind::Dictionary => {
            detail.dictionary_sorted = header
                .dictionary_page_header
                .as_ref()
                .and_then(|value| value.is_sorted);
        }
        ParquetPageKind::DataPageV1 => {
            if let Some(value) = header.data_page_header.as_ref() {
                detail.definition_level_encoding =
                    Some(encoding_name(value.definition_level_encoding.0).to_string());
                detail.repetition_level_encoding =
                    Some(encoding_name(value.repetition_level_encoding.0).to_string());
            }
        }
        ParquetPageKind::DataPageV2 => {
            detail.definition_level_encoding = Some("RLE".to_string());
            detail.repetition_level_encoding = Some("RLE".to_string());
            detail.v2_values_compressed = Some(
                header
                    .data_page_header_v2
                    .as_ref()
                    .and_then(|value| value.is_compressed)
                    .unwrap_or(true),
            );
        }
        ParquetPageKind::Index | ParquetPageKind::Unknown => {}
    }
    detail
}

/// A Page's first bytes as the file stores them, from its header's first
/// byte: one byte-view window, or the whole Page when it is shorter.
fn read_page_first_window(
    current: &ParquetSubject,
    selected: &ParquetPage,
) -> CommandResult<Vec<u8>> {
    let (start, length) = page_stored_extent(selected)?;
    let mut window = vec![0; usize::try_from(length.min(BYTE_WINDOW_BYTES)).unwrap_or(0)];
    current
        .positional_file()?
        .read_exact_at(&mut window, start)
        .map_err(|error| format!("Could not read selected Parquet Page bytes: {error}"))?;
    Ok(window)
}

/// What Page Detail found in a Page's payload: the codec-decoded payload,
/// its layout into sections, and the decoded positions.
struct PayloadEvidence {
    layout: PagePayloadLayout,
    decoded: PageDecodedPayload,
    entries: PageDecodedEntries,
}

impl PayloadEvidence {
    /// A payload Page Detail could not decode or lay out, and why.
    fn unavailable(code: &'static str, message: String, decoded: PageDecodedPayload) -> Self {
        Self {
            layout: PagePayloadLayout {
                sections: Vec::new(),
            },
            decoded,
            entries: PageDecodedEntries::Unavailable { code, message },
        }
    }
}

/// Why Page Detail does not decode this Page's payload at all, or `None`
/// when it does: only a Dictionary or Data Page's payload, and only within
/// the payload limit, so a larger Page is never read whole.
fn undecoded_payload(selected: &ParquetPage) -> Option<PayloadEvidence> {
    if !matches!(
        selected.kind,
        ParquetPageKind::Dictionary | ParquetPageKind::DataPageV1 | ParquetPageKind::DataPageV2
    ) {
        return Some(PayloadEvidence::unavailable(
            "pageKindHasNoLevelEntries",
            "This physical Page kind has no supported level/value detail. Its bytes as stored remain available."
                .to_string(),
            PageDecodedPayload::Unavailable {
                message: "Page Detail decodes only Dictionary and Data Page payloads.".to_string(),
            },
        ));
    }
    if selected.compressed_bytes > MAX_PAGE_DETAIL_PAYLOAD_BYTES
        || selected.uncompressed_bytes > MAX_PAGE_DETAIL_PAYLOAD_BYTES
    {
        return Some(PayloadEvidence::unavailable(
            "pageDetailPayloadTooLarge",
            format!(
                "This Page exceeds the {MAX_PAGE_DETAIL_PAYLOAD_BYTES}-byte Page Detail payload limit. Its header and its bytes as stored remain available."
            ),
            PageDecodedPayload::Unavailable {
                message: format!(
                    "This Page stores {} bytes that decode to {} bytes; Page Detail decodes a payload of at most {MAX_PAGE_DETAIL_PAYLOAD_BYTES} bytes.",
                    selected.compressed_bytes, selected.uncompressed_bytes
                ),
            },
        ));
    }
    None
}

fn page_detail_payload(
    current: &ParquetSubject,
    group: &datafusion::parquet::file::metadata::RowGroupMetaData,
    chunk: &ColumnChunkMetaData,
    descriptor: datafusion::parquet::schema::types::ColumnDescPtr,
    pages: &[ParquetPage],
    selected: &ParquetPage,
    raw_header: &PageHeader,
) -> CommandResult<PayloadEvidence> {
    if let Some(undecoded) = undecoded_payload(selected) {
        return Ok(undecoded);
    }
    finish_page_detail_payload(
        descriptor,
        selected,
        raw_header,
        read_supported_page(current, group, chunk, pages, selected.ordinal),
    )
}

fn finish_page_detail_payload(
    descriptor: datafusion::parquet::schema::types::ColumnDescPtr,
    selected: &ParquetPage,
    raw_header: &PageHeader,
    loaded: CommandResult<(Page, Option<Page>, Option<String>)>,
) -> CommandResult<PayloadEvidence> {
    let (target, dictionary, dictionary_unavailable) = match loaded {
        Ok(payload) => payload,
        Err(message) => {
            return Ok(PayloadEvidence::unavailable(
                "pageDetailPayloadUnavailable",
                message.clone(),
                PageDecodedPayload::Unavailable { message },
            ));
        }
    };
    let payload = target.buffer();
    let decoded = PageDecodedPayload::Available {
        length: payload.len() as u64,
        first_window: payload
            .slice(..payload.len().min(BYTE_WINDOW_BYTES as usize))
            .to_vec(),
    };
    let layout = match page_payload_layout(&target, raw_header, &descriptor) {
        Ok(layout) => layout,
        Err(message) => {
            return Ok(PayloadEvidence::unavailable(
                "pageDetailLayoutUnavailable",
                message,
                decoded,
            ));
        }
    };
    let index_source = dictionary_index_source(&target, &layout, dictionary.as_ref());
    let evidence = |entries| PayloadEvidence {
        layout,
        decoded,
        entries,
    };
    if matches!(selected.kind, ParquetPageKind::Dictionary) {
        return Ok(evidence(PageDecodedEntries::Unavailable {
            code: "pageKindHasNoLevelEntries",
            message: "Dictionary Pages store the lookup dictionary used by later Data Pages; they do not contain repetition/definition level entries."
                .to_string(),
        }));
    }
    let total = selected.num_values.unwrap_or(0);
    if total > MAX_PAGE_DETAIL_VALUES {
        return Ok(evidence(PageDecodedEntries::Unavailable {
            code: "pageDetailValueCountTooLarge",
            message: format!(
                "This Page declares {total} level/value positions, above the {MAX_PAGE_DETAIL_VALUES}-position Page Detail decode limit. Its storage layout remains available."
            ),
        }));
    }
    if let Some(message) = dictionary_unavailable {
        return Ok(evidence(PageDecodedEntries::Unavailable {
            code: "pageDetailDecodeUnavailable",
            message,
        }));
    }
    let decoded_entries = decode_page_entries(descriptor, dictionary, target, total, &index_source)
        .unwrap_or_else(|message| PageDecodedEntries::Unavailable {
            code: "pageDetailDecodeUnavailable",
            message,
        });
    Ok(evidence(decoded_entries))
}

/// Where a selected Data Page's dictionary indices are, before its levels are
/// decoded: nowhere for a value encoding without a dictionary, or its own
/// codec-decoded values section beside its dictionary's entry count.
enum DictionaryIndexSource {
    NotEncoded,
    Encoded {
        values: bytes::Bytes,
        dictionary_entries: Option<u32>,
    },
    Unlocated(String),
}

fn dictionary_index_source(
    target: &Page,
    layout: &PagePayloadLayout,
    dictionary: Option<&Page>,
) -> DictionaryIndexSource {
    let encoding = match target {
        Page::DataPage { encoding, .. } | Page::DataPageV2 { encoding, .. } => *encoding,
        Page::DictionaryPage { .. } => return DictionaryIndexSource::NotEncoded,
    };
    if !matches!(
        encoding,
        Encoding::PLAIN_DICTIONARY | Encoding::RLE_DICTIONARY
    ) {
        return DictionaryIndexSource::NotEncoded;
    }
    let payload = target.buffer();
    let values = layout
        .sections
        .iter()
        .find(|section| matches!(section.kind, PagePayloadSectionKind::EncodedValues))
        .and_then(|section| {
            let start = usize::try_from(section.decompressed_offset).ok()?;
            let end = start.checked_add(usize::try_from(section.byte_length).ok()?)?;
            (end <= payload.len()).then(|| payload.slice(start..end))
        });
    let Some(values) = values else {
        return DictionaryIndexSource::Unlocated(
            "The Page's value stream is not a section of its decoded payload layout".to_string(),
        );
    };
    let dictionary_entries = dictionary.and_then(|page| match page {
        Page::DictionaryPage { num_values, .. } => Some(*num_values),
        _ => None,
    });
    DictionaryIndexSource::Encoded {
        values,
        dictionary_entries,
    }
}

/// Decode the index each present physical value consumes from a
/// dictionary-encoded value stream: a one-byte bit width, then exactly
/// `present` indices, each below the dictionary's entry count, as one checked
/// RLE/bit-packed hybrid stream (`prisena-parquet-admission`). Only the
/// indices of the first `MAX_PAGE_DETAIL_ENTRIES` values are kept, which
/// covers every retained entry; the whole stream is still checked.
fn page_dictionary_indices(
    source: &DictionaryIndexSource,
    present: usize,
) -> (PageDictionaryIndices, Vec<u32>) {
    let unavailable = |code, message| {
        (
            PageDictionaryIndices::Unavailable { code, message },
            Vec::new(),
        )
    };
    let (values, dictionary_entries) = match source {
        DictionaryIndexSource::NotEncoded => {
            return (PageDictionaryIndices::NotEncoded, Vec::new());
        }
        DictionaryIndexSource::Unlocated(message) => {
            return unavailable("pageDictionaryIndicesUnavailable", message.clone());
        }
        DictionaryIndexSource::Encoded {
            values,
            dictionary_entries,
        } => (values, dictionary_entries),
    };
    let Some(entries) = dictionary_entries.and_then(|entries| usize::try_from(entries).ok()) else {
        return unavailable(
            "pageDictionaryIndicesUnavailable",
            "The Column Chunk's dictionary Page was not decoded, so its entry count is unknown"
                .to_string(),
        );
    };
    let mut retained = Vec::with_capacity(present.min(MAX_PAGE_DETAIL_ENTRIES));
    let walked = walk_dictionary_indices(
        values,
        present,
        entries,
        |_| Ok::<(), Infallible>(()),
        |position, index| {
            if position < MAX_PAGE_DETAIL_ENTRIES {
                retained.push(index);
            }
            Ok(())
        },
    );
    match walked {
        Ok(bit_width) => (PageDictionaryIndices::Decoded { bit_width }, retained),
        Err(HybridError::Invalid(reason)) => unavailable(
            "pageDictionaryIndicesInvalid",
            format!(
                "The Page's value stream does not hold exactly one dictionary index below the dictionary's {entries} entries for each of its {present} present values ({reason})"
            ),
        ),
        Err(HybridError::Caller(never)) => match never {},
    }
}

fn read_supported_page(
    current: &ParquetSubject,
    group: &datafusion::parquet::file::metadata::RowGroupMetaData,
    chunk: &ColumnChunkMetaData,
    pages: &[ParquetPage],
    target_ordinal: usize,
) -> CommandResult<(Page, Option<Page>, Option<String>)> {
    let target = pages
        .get(target_ordinal)
        .ok_or_else(|| "Selected physical Page is absent from its scanned inventory".to_string())?;
    let first_data = pages
        .iter()
        .find(|page| {
            matches!(
                page.kind,
                ParquetPageKind::DataPageV1 | ParquetPageKind::DataPageV2
            )
        })
        .ok_or_else(|| "Column Chunk has no supported data Page".to_string())?;
    let dictionary_inventory = pages
        .iter()
        .take(first_data.ordinal)
        .find(|page| matches!(page.kind, ParquetPageKind::Dictionary));
    let target_is_dictionary = matches!(target.kind, ParquetPageKind::Dictionary);
    let target_needs_dictionary = target.num_values.unwrap_or(0) <= MAX_PAGE_DETAIL_VALUES
        && matches!(
            target.encoding.as_deref(),
            Some("PLAIN_DICTIONARY" | "RLE_DICTIONARY")
        );
    let dictionary_unavailable = dictionary_inventory
        .filter(|dictionary| {
            target_needs_dictionary
                && (dictionary.compressed_bytes > MAX_PAGE_DETAIL_PAYLOAD_BYTES
                    || dictionary.uncompressed_bytes > MAX_PAGE_DETAIL_PAYLOAD_BYTES
                    || dictionary.num_values.unwrap_or(0) > MAX_PAGE_DETAIL_VALUES)
        })
        .map(|dictionary| {
            format!(
                "The dictionary required by this Column Chunk exceeds the bounded Page Detail decode limits ({} bytes compressed, {} bytes uncompressed, {} values)",
                dictionary.compressed_bytes,
                dictionary.uncompressed_bytes,
                dictionary.num_values.unwrap_or(0)
            )
        });

    let mut locations = vec![page_location(first_data)?];
    let target_is_first_data = target.ordinal == first_data.ordinal;
    if !target_is_first_data && !target_is_dictionary {
        locations.push(page_location(target)?);
    }
    let file = current.positional_file()?;
    let total_rows = usize::try_from(nonnegative_i64(group.num_rows()))
        .map_err(|_| "Row Group row count is too large for Page Detail".to_string())?;
    let mut reader = SerializedPageReader::new(Arc::new(file), chunk, total_rows, Some(locations))
        .map_err(|error| format!("Could not prepare selected Parquet Page Detail: {error}"))?;

    let dictionary = if dictionary_inventory.is_some() {
        if target_is_dictionary || (target_needs_dictionary && dictionary_unavailable.is_none()) {
            Some(
                reader
                    .get_next_page()
                    .map_err(|error| format!("Could not decode Parquet dictionary Page: {error}"))?
                    .ok_or_else(|| {
                        "Parquet payload reader omitted the dictionary Page".to_string()
                    })?,
            )
        } else {
            reader
                .skip_next_page()
                .map_err(|error| format!("Could not skip unrelated dictionary Page: {error}"))?;
            None
        }
    } else {
        None
    };
    if target_is_dictionary {
        return dictionary
            .map(|dictionary| (dictionary, None, None))
            .ok_or_else(|| "Selected dictionary Page was not found by parquet-rs".to_string());
    }
    if !target_is_first_data {
        reader
            .skip_next_page()
            .map_err(|error| format!("Could not skip the first data Page: {error}"))?;
    }
    let target = reader
        .get_next_page()
        .map_err(|error| format!("Could not decode selected Parquet Page payload: {error}"))?
        .ok_or_else(|| "Parquet payload reader omitted the selected data Page".to_string())?;
    Ok((target, dictionary, dictionary_unavailable))
}

/// Load one selected Page through a sparse source holding only the ranges
/// it needs: the Page itself and, with `with_dictionary`, the dictionary a
/// dictionary-encoded Data Page decodes against. A decoded byte window needs
/// only the Page's own payload, so it leaves the dictionary unread.
async fn read_supported_page_from_random_access<Reader>(
    source: &Reader,
    source_len: u64,
    group: &datafusion::parquet::file::metadata::RowGroupMetaData,
    chunk: &ColumnChunkMetaData,
    pages: &[ParquetPage],
    target_ordinal: usize,
    with_dictionary: bool,
) -> CommandResult<(Page, Option<Page>, Option<String>)>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    let target = pages
        .get(target_ordinal)
        .ok_or_else(|| "Selected physical Page is absent from its scanned inventory".to_owned())?;
    let first_data = pages
        .iter()
        .find(|page| {
            matches!(
                page.kind,
                ParquetPageKind::DataPageV1 | ParquetPageKind::DataPageV2
            )
        })
        .ok_or_else(|| "Column Chunk has no supported data Page".to_owned())?;
    let dictionary_inventory = pages
        .iter()
        .take(first_data.ordinal)
        .find(|page| matches!(page.kind, ParquetPageKind::Dictionary));
    let target_is_dictionary = matches!(target.kind, ParquetPageKind::Dictionary);
    let target_needs_dictionary = with_dictionary
        && target.num_values.unwrap_or(0) <= MAX_PAGE_DETAIL_VALUES
        && matches!(
            target.encoding.as_deref(),
            Some("PLAIN_DICTIONARY" | "RLE_DICTIONARY")
        );
    let dictionary_unavailable = dictionary_inventory
        .filter(|dictionary| {
            target_needs_dictionary
                && (dictionary.compressed_bytes > MAX_PAGE_DETAIL_PAYLOAD_BYTES
                    || dictionary.uncompressed_bytes > MAX_PAGE_DETAIL_PAYLOAD_BYTES
                    || dictionary.num_values.unwrap_or(0) > MAX_PAGE_DETAIL_VALUES)
        })
        .map(|dictionary| {
            format!(
                "The dictionary required by this Column Chunk exceeds the bounded Page Detail decode limits ({} bytes compressed, {} bytes uncompressed, {} values)",
                dictionary.compressed_bytes,
                dictionary.uncompressed_bytes,
                dictionary.num_values.unwrap_or(0)
            )
        });

    let mut locations = vec![page_location(first_data)?];
    let target_is_first_data = target.ordinal == first_data.ordinal;
    if !target_is_first_data && !target_is_dictionary {
        locations.push(page_location(target)?);
    }

    let mut regions = Vec::with_capacity(2);
    let load_dictionary = dictionary_inventory.is_some()
        && (target_is_dictionary || (target_needs_dictionary && dictionary_unavailable.is_none()));
    if load_dictionary {
        let dictionary_start = chunk.byte_range().0;
        let dictionary_end = first_data.offset;
        regions.push(
            read_sparse_page_region(source, source_len, dictionary_start, dictionary_end).await?,
        );
    }
    if !target_is_dictionary {
        let target_end = target
            .offset
            .checked_add(target.header_bytes)
            .and_then(|offset| offset.checked_add(target.compressed_bytes))
            .ok_or_else(|| "Selected Parquet Page byte range overflowed".to_owned())?;
        regions.push(read_sparse_page_region(source, source_len, target.offset, target_end).await?);
    }

    let sparse = SparsePageSource {
        len: source_len,
        regions,
    };
    let total_rows = usize::try_from(nonnegative_i64(group.num_rows()))
        .map_err(|_| "Row Group row count is too large for Page Detail".to_owned())?;
    let mut page_reader =
        SerializedPageReader::new(Arc::new(sparse), chunk, total_rows, Some(locations))
            .map_err(|error| format!("Could not prepare selected Parquet Page Detail: {error}"))?;

    let dictionary = if dictionary_inventory.is_some() {
        if load_dictionary {
            Some(
                page_reader
                    .get_next_page()
                    .map_err(|error| format!("Could not decode Parquet dictionary Page: {error}"))?
                    .ok_or_else(|| {
                        "Parquet payload reader omitted the dictionary Page".to_owned()
                    })?,
            )
        } else {
            page_reader
                .skip_next_page()
                .map_err(|error| format!("Could not skip unrelated dictionary Page: {error}"))?;
            None
        }
    } else {
        None
    };
    if target_is_dictionary {
        return dictionary
            .map(|dictionary| (dictionary, None, None))
            .ok_or_else(|| "Selected dictionary Page was not found by parquet-rs".to_owned());
    }
    if !target_is_first_data {
        page_reader
            .skip_next_page()
            .map_err(|error| format!("Could not skip the first data Page: {error}"))?;
    }
    let target = page_reader
        .get_next_page()
        .map_err(|error| format!("Could not decode selected Parquet Page payload: {error}"))?
        .ok_or_else(|| "Parquet payload reader omitted the selected data Page".to_owned())?;
    Ok((target, dictionary, dictionary_unavailable))
}

async fn read_sparse_page_region<Reader>(
    source: &Reader,
    source_len: u64,
    start: u64,
    end: u64,
) -> CommandResult<SparsePageRegion>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    if end <= start || end > source_len {
        return Err("Selected Parquet Page range is outside its bound object".to_owned());
    }
    let bytes = read_random_access_range(source, start..end).await?;
    Ok(SparsePageRegion { start, bytes })
}

struct SparsePageRegion {
    start: u64,
    bytes: bytes::Bytes,
}

struct SparsePageSource {
    len: u64,
    regions: Vec<SparsePageRegion>,
}

impl Length for SparsePageSource {
    fn len(&self) -> u64 {
        self.len
    }
}

impl ChunkReader for SparsePageSource {
    type T = Cursor<bytes::Bytes>;

    fn get_read(&self, start: u64) -> ParquetResult<Self::T> {
        let region = self.region(start, 0)?;
        let offset = usize::try_from(start - region.start)?;
        Ok(Cursor::new(region.bytes.slice(offset..)))
    }

    fn get_bytes(&self, start: u64, length: usize) -> ParquetResult<bytes::Bytes> {
        let region = self.region(start, length)?;
        let offset = usize::try_from(start - region.start)?;
        let end = offset.checked_add(length).ok_or_else(|| {
            datafusion::parquet::errors::ParquetError::General(
                "Sparse Parquet Page range overflowed".to_owned(),
            )
        })?;
        Ok(region.bytes.slice(offset..end))
    }
}

impl SparsePageSource {
    fn region(&self, start: u64, length: usize) -> ParquetResult<&SparsePageRegion> {
        let length = u64::try_from(length)?;
        let end = start.checked_add(length).ok_or_else(|| {
            datafusion::parquet::errors::ParquetError::General(
                "Sparse Parquet Page range overflowed".to_owned(),
            )
        })?;
        self.regions
            .iter()
            .find(|region| {
                let region_end = region.start.saturating_add(region.bytes.len() as u64);
                start >= region.start && end <= region_end
            })
            .ok_or_else(|| {
                datafusion::parquet::errors::ParquetError::General(
                    "Parquet decoder requested bytes outside the admitted Page Detail ranges"
                        .to_owned(),
                )
            })
    }
}

fn page_location(page: &ParquetPage) -> CommandResult<PageLocation> {
    let compressed_page_size = page
        .header_bytes
        .checked_add(page.compressed_bytes)
        .ok_or_else(|| "Parquet Page stored length overflowed".to_string())?;
    Ok(PageLocation {
        offset: i64::try_from(page.offset)
            .map_err(|_| "Parquet Page offset is too large".to_string())?,
        compressed_page_size: i32::try_from(compressed_page_size)
            .map_err(|_| "Parquet Page stored length is too large".to_string())?,
        first_row_index: i64::try_from(page.first_row_index.unwrap_or(0))
            .map_err(|_| "Parquet Page first-row index is too large".to_string())?,
    })
}

fn page_payload_layout(
    page: &Page,
    raw_header: &PageHeader,
    descriptor: &datafusion::parquet::schema::types::ColumnDescriptor,
) -> CommandResult<PagePayloadLayout> {
    let bytes = page.buffer().as_ref();
    let mut sections = Vec::new();
    match page {
        Page::DictionaryPage { encoding, .. } => {
            sections.push(page_payload_section(
                PagePayloadSectionKind::DictionaryValues,
                Some(format!("{encoding:?}")),
                0,
                bytes,
            )?);
        }
        Page::DataPage {
            num_values,
            encoding,
            def_level_encoding,
            rep_level_encoding,
            ..
        } => {
            let mut offset = 0_usize;
            if descriptor.max_rep_level() > 0 {
                let length = v1_level_section_length(
                    &bytes[offset..],
                    descriptor.max_rep_level(),
                    *num_values,
                    raw_header
                        .data_page_header
                        .as_ref()
                        .map(|header| header.repetition_level_encoding.0)
                        .unwrap_or(-1),
                )?;
                sections.push(page_payload_section(
                    PagePayloadSectionKind::RepetitionLevels,
                    Some(format!("{rep_level_encoding:?}")),
                    offset,
                    &bytes[offset..offset + length],
                )?);
                offset += length;
            }
            if descriptor.max_def_level() > 0 {
                let length = v1_level_section_length(
                    &bytes[offset..],
                    descriptor.max_def_level(),
                    *num_values,
                    raw_header
                        .data_page_header
                        .as_ref()
                        .map(|header| header.definition_level_encoding.0)
                        .unwrap_or(-1),
                )?;
                sections.push(page_payload_section(
                    PagePayloadSectionKind::DefinitionLevels,
                    Some(format!("{def_level_encoding:?}")),
                    offset,
                    &bytes[offset..offset + length],
                )?);
                offset += length;
            }
            sections.push(page_payload_section(
                PagePayloadSectionKind::EncodedValues,
                Some(format!("{encoding:?}")),
                offset,
                &bytes[offset..],
            )?);
        }
        Page::DataPageV2 {
            encoding,
            def_levels_byte_len,
            rep_levels_byte_len,
            ..
        } => {
            let rep_length = usize::try_from(*rep_levels_byte_len)
                .map_err(|_| "V2 repetition-level section is too large".to_string())?;
            let def_length = usize::try_from(*def_levels_byte_len)
                .map_err(|_| "V2 definition-level section is too large".to_string())?;
            let values_offset = rep_length
                .checked_add(def_length)
                .ok_or_else(|| "V2 level section lengths overflowed".to_string())?;
            if values_offset > bytes.len() {
                return Err("V2 level sections extend beyond the decoded Page payload".to_string());
            }
            if rep_length > 0 {
                sections.push(page_payload_section(
                    PagePayloadSectionKind::RepetitionLevels,
                    Some("RLE".to_string()),
                    0,
                    &bytes[..rep_length],
                )?);
            }
            if def_length > 0 {
                sections.push(page_payload_section(
                    PagePayloadSectionKind::DefinitionLevels,
                    Some("RLE".to_string()),
                    rep_length,
                    &bytes[rep_length..values_offset],
                )?);
            }
            sections.push(page_payload_section(
                PagePayloadSectionKind::EncodedValues,
                Some(format!("{encoding:?}")),
                values_offset,
                &bytes[values_offset..],
            )?);
        }
    }
    Ok(PagePayloadLayout { sections })
}

fn v1_level_section_length(
    bytes: &[u8],
    max_level: i16,
    num_values: u32,
    encoding: i32,
) -> CommandResult<usize> {
    match encoding {
        3 => {
            let prefix = bytes
                .get(..4)
                .ok_or_else(|| "V1 RLE level section is missing its 4-byte length".to_string())?;
            let encoded = u32::from_le_bytes(prefix.try_into().unwrap());
            let length = 4_usize
                .checked_add(usize::try_from(encoded).unwrap_or(usize::MAX))
                .ok_or_else(|| "V1 RLE level section length overflowed".to_string())?;
            if length > bytes.len() {
                return Err(
                    "V1 RLE level section extends beyond the decoded Page payload".to_string(),
                );
            }
            Ok(length)
        }
        4 => {
            let bit_width = if max_level <= 0 {
                0
            } else {
                (i16::BITS - (max_level as u16).leading_zeros()) as usize
            };
            let bits = usize::try_from(num_values)
                .unwrap_or(usize::MAX)
                .checked_mul(bit_width)
                .ok_or_else(|| "V1 BIT_PACKED level section length overflowed".to_string())?;
            let length = bits.saturating_add(7) / 8;
            if length > bytes.len() {
                return Err(
                    "V1 BIT_PACKED level section extends beyond the decoded Page payload"
                        .to_string(),
                );
            }
            Ok(length)
        }
        _ => Err(format!(
            "V1 Page declares unsupported level encoding {}",
            encoding_name(encoding)
        )),
    }
}

fn page_payload_section(
    kind: PagePayloadSectionKind,
    encoding: Option<String>,
    offset: usize,
    bytes: &[u8],
) -> CommandResult<PagePayloadSection> {
    let prefix_length = bytes.len().min(MAX_PAGE_DETAIL_PREFIX_BYTES);
    Ok(PagePayloadSection {
        kind,
        encoding,
        decompressed_offset: u64::try_from(offset)
            .map_err(|_| "Page payload section offset is too large".to_string())?,
        byte_length: u64::try_from(bytes.len())
            .map_err(|_| "Page payload section length is too large".to_string())?,
        encoded_prefix_hex: hex_of(&bytes[..prefix_length]),
        sampled_bytes: prefix_length,
        sample_truncated: prefix_length < bytes.len(),
    })
}

/// A deliberately tiny Page source for decoding exactly one selected data
/// Page, plus the dictionary that precedes it when the Page uses dictionary
/// encoding. Keeping this adapter private prevents parquet-rs' Page model from
/// becoming part of Prisena's command contract.
struct PageDetailReader {
    pages: VecDeque<Page>,
}

impl PageDetailReader {
    fn new(dictionary: Option<Page>, target: Page) -> Self {
        let mut pages = VecDeque::with_capacity(2);
        if let Some(dictionary) = dictionary {
            pages.push_back(dictionary);
        }
        pages.push_back(target);
        Self { pages }
    }
}

impl Iterator for PageDetailReader {
    type Item = ParquetResult<Page>;

    fn next(&mut self) -> Option<Self::Item> {
        self.pages.pop_front().map(Ok)
    }
}

impl PageReader for PageDetailReader {
    fn get_next_page(&mut self) -> ParquetResult<Option<Page>> {
        Ok(self.pages.pop_front())
    }

    fn peek_next_page(&mut self) -> ParquetResult<Option<PageMetadata>> {
        Ok(self.pages.front().map(page_metadata))
    }

    fn skip_next_page(&mut self) -> ParquetResult<()> {
        self.pages.pop_front();
        Ok(())
    }
}

fn page_metadata(page: &Page) -> PageMetadata {
    match page {
        Page::DataPage { num_values, .. } => PageMetadata {
            num_rows: None,
            num_levels: Some(*num_values as usize),
            is_dict: false,
        },
        Page::DataPageV2 {
            num_values,
            num_rows,
            ..
        } => PageMetadata {
            num_rows: Some(*num_rows as usize),
            num_levels: Some(*num_values as usize),
            is_dict: false,
        },
        Page::DictionaryPage { .. } => PageMetadata {
            num_rows: None,
            num_levels: None,
            is_dict: true,
        },
    }
}

fn decode_page_entries(
    descriptor: datafusion::parquet::schema::types::ColumnDescPtr,
    dictionary: Option<Page>,
    target: Page,
    total: u64,
    index_source: &DictionaryIndexSource,
) -> CommandResult<PageDecodedEntries> {
    let total_usize = usize::try_from(total)
        .map_err(|_| "Page Detail value count is too large for this platform".to_string())?;
    let max_definition_level = descriptor.max_def_level();
    let max_repetition_level = descriptor.max_rep_level();
    let reader = get_column_reader(
        descriptor,
        Box::new(PageDetailReader::new(dictionary, target)),
    );

    macro_rules! decode_typed_reader {
        ($reader:expr, $format:expr) => {{
            let mut reader = $reader;
            let mut definition_levels = Vec::with_capacity(total_usize);
            let mut repetition_levels = Vec::with_capacity(total_usize);
            let mut values = Vec::with_capacity(total_usize);
            let (_records_read, values_read, levels_read) = reader
                .read_records(
                    total_usize.max(1),
                    (max_definition_level > 0).then_some(&mut definition_levels),
                    (max_repetition_level > 0).then_some(&mut repetition_levels),
                    &mut values,
                )
                .map_err(|error| format!("Could not decode selected Page levels and values: {error}"))?;
            if levels_read != total_usize {
                return Err(format!(
                    "Selected Page declared {total_usize} level/value positions but parquet-rs decoded {levels_read}"
                ));
            }
            if values_read != values.len() {
                return Err(
                    "Parquet Page decoder returned an inconsistent physical value count"
                        .to_string(),
                );
            }
            let (dictionary_indices, indices) = page_dictionary_indices(index_source, values_read);
            decoded_entries_from_values(
                total,
                max_definition_level,
                max_repetition_level,
                &definition_levels,
                &repetition_levels,
                &values,
                (dictionary_indices, &indices),
                $format,
            )
        }};
    }

    match reader {
        ColumnReader::BoolColumnReader(reader) => {
            decode_typed_reader!(reader, |value: &bool| bounded_display(value.to_string()))
        }
        ColumnReader::Int32ColumnReader(reader) => {
            decode_typed_reader!(reader, |value: &i32| bounded_display(value.to_string()))
        }
        ColumnReader::Int64ColumnReader(reader) => {
            decode_typed_reader!(reader, |value: &i64| bounded_display(value.to_string()))
        }
        ColumnReader::Int96ColumnReader(reader) => {
            decode_typed_reader!(reader, |value: &datafusion::parquet::data_type::Int96| {
                bounded_display(value.to_string())
            })
        }
        ColumnReader::FloatColumnReader(reader) => {
            decode_typed_reader!(reader, |value: &f32| bounded_display(value.to_string()))
        }
        ColumnReader::DoubleColumnReader(reader) => {
            decode_typed_reader!(reader, |value: &f64| bounded_display(value.to_string()))
        }
        ColumnReader::ByteArrayColumnReader(reader) => decode_typed_reader!(
            reader,
            |value: &datafusion::parquet::data_type::ByteArray| bounded_bytes(value.data())
        ),
        ColumnReader::FixedLenByteArrayColumnReader(reader) => decode_typed_reader!(
            reader,
            |value: &datafusion::parquet::data_type::FixedLenByteArray| bounded_bytes(value.data())
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn decoded_entries_from_values<T, F>(
    total: u64,
    max_definition_level: i16,
    max_repetition_level: i16,
    definition_levels: &[i16],
    repetition_levels: &[i16],
    values: &[T],
    (dictionary_indices, indices): (PageDictionaryIndices, &[u32]),
    mut format_value: F,
) -> CommandResult<PageDecodedEntries>
where
    F: FnMut(&T) -> (String, bool),
{
    let total_usize = usize::try_from(total)
        .map_err(|_| "Page Detail value count is too large for this platform".to_string())?;
    if max_definition_level > 0 && definition_levels.len() != total_usize {
        return Err(format!(
            "Selected Page declared {total_usize} definition levels but parquet-rs decoded {}",
            definition_levels.len()
        ));
    }
    if max_repetition_level > 0 && repetition_levels.len() != total_usize {
        return Err(format!(
            "Selected Page declared {total_usize} repetition levels but parquet-rs decoded {}",
            repetition_levels.len()
        ));
    }

    let mut value_cursor = 0_usize;
    let mut byte_limited = false;
    let mut items = Vec::with_capacity(total_usize.min(MAX_PAGE_DETAIL_ENTRIES));
    for position in 0..total_usize {
        let definition_level = (max_definition_level > 0).then(|| definition_levels[position]);
        let repetition_level = (max_repetition_level > 0).then(|| repetition_levels[position]);
        let physical_value_present = definition_level
            .map(|level| level == max_definition_level)
            .unwrap_or(true);
        let physical_value_ordinal = if physical_value_present {
            Some(
                u64::try_from(value_cursor)
                    .map_err(|_| "Page Detail physical value ordinal is too large".to_string())?,
            )
        } else {
            None
        };
        // The index the value at this ordinal consumed, only where the value
        // stream's indices were decoded.
        let dictionary_index = (physical_value_present
            && matches!(dictionary_indices, PageDictionaryIndices::Decoded { .. }))
        .then(|| indices.get(value_cursor).copied())
        .flatten();
        let (decoded_physical_value, display_truncated) = if physical_value_present {
            let value = values.get(value_cursor).ok_or_else(|| {
                "Parquet Page definition levels refer to more physical values than were decoded"
                    .to_string()
            })?;
            value_cursor = value_cursor.saturating_add(1);
            let (display, truncated) = format_value(value);
            (Some(display), truncated)
        } else {
            (None, false)
        };
        byte_limited |= display_truncated;
        if items.len() < MAX_PAGE_DETAIL_ENTRIES {
            items.push(PageDecodedEntry {
                position: u64::try_from(position)
                    .map_err(|_| "Page Detail position is too large".to_string())?,
                repetition_level,
                definition_level,
                physical_value_ordinal,
                dictionary_index,
                physical_value_present,
                decoded_physical_value,
                display_truncated,
            });
        }
    }
    if value_cursor != values.len() {
        return Err(format!(
            "Parquet Page definition levels account for {value_cursor} physical values but parquet-rs decoded {}",
            values.len()
        ));
    }

    Ok(PageDecodedEntries::Available {
        total,
        truncated: total_usize > items.len(),
        items,
        byte_limited,
        dictionary_indices,
    })
}

fn bounded_display(value: String) -> (String, bool) {
    let truncated = value.chars().count() > MAX_PAGE_DETAIL_VALUE_DISPLAY_CHARS;
    (
        truncate_chars(value, MAX_PAGE_DETAIL_VALUE_DISPLAY_CHARS),
        truncated,
    )
}

fn bounded_bytes(value: &[u8]) -> (String, bool) {
    // The `0x` marker plus 255 sampled bytes is exactly 512 ASCII characters.
    let retained = value
        .len()
        .min((MAX_PAGE_DETAIL_VALUE_DISPLAY_CHARS - 2) / 2);
    let mut display = String::with_capacity(2 + retained.saturating_mul(2));
    display.push_str("0x");
    display.push_str(&hex_of(&value[..retained]));
    (display, retained < value.len())
}

pub fn preview_parquet_data(
    current: &ParquetSubject,
    scope: ParquetPreviewScope,
    offset: usize,
    requested_limit: usize,
) -> CommandResult<ParquetDataPreview> {
    contained("data Preview read", || {
        local_preview(current, scope, offset, requested_limit)
    })
}

fn local_preview(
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

    let file = current.positional_file()?;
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
    let outcome = build_preview_response(
        current,
        plan,
        start,
        reader_limit,
        limit,
        arrow_schema,
        &mut reader,
    );
    ensure_unchanged(current)?;
    outcome
}

/// Read one bounded Preview through a caller-owned, revision-guarded random
/// source while reusing the retained Open-time metadata and Page arena.
pub async fn preview_parquet_data_from_random_access(
    current: &ParquetSubject,
    reader: Arc<dyn ParquetRandomAccess>,
    scope: ParquetPreviewScope,
    offset: usize,
    requested_limit: usize,
) -> CommandResult<ParquetDataPreview> {
    contained_async(
        "data Preview read",
        preview_from_random_access(current, reader, scope, offset, requested_limit),
    )
    .await
}

async fn preview_from_random_access(
    current: &ParquetSubject,
    reader: Arc<dyn ParquetRandomAccess>,
    scope: ParquetPreviewScope,
    offset: usize,
    requested_limit: usize,
) -> CommandResult<ParquetDataPreview> {
    let plan = match build_preview_plan(current, &scope)? {
        PreviewPlanOutcome::Readable(plan) => plan,
        PreviewPlanOutcome::Unavailable {
            code,
            message,
            warnings,
        } => {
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

    let schema_descr = current.metadata.file_metadata().schema_descr();
    let projection = ProjectionMask::leaves(schema_descr, plan.leaf_columns.iter().copied());
    let metadata =
        ArrowReaderMetadata::try_new(Arc::clone(&current.metadata), ArrowReaderOptions::new())
            .map_err(|error| format!("Could not prepare remote Parquet metadata: {error}"))?;
    let input = RandomAccessAsyncFileReader {
        reader,
        metadata: Arc::clone(&current.metadata),
    };
    let mut builder = ParquetRecordBatchStreamBuilder::new_with_metadata(input, metadata)
        .with_projection(projection)
        .with_offset(reader_offset)
        .with_limit(reader_limit)
        .with_batch_size(limit.max(1));
    if let Some(row_groups) = plan.row_groups.clone() {
        builder = builder.with_row_groups(row_groups);
    }
    let stream = builder
        .build()
        .map_err(|error| format!("Could not build remote Parquet data preview reader: {error}"))?;
    let arrow_schema = Arc::clone(stream.schema());
    let batches = stream
        .try_collect::<Vec<_>>()
        .await
        .map_err(|error| format!("Could not read remote Parquet data preview: {error}"))?;
    build_preview_response(
        current,
        plan,
        start,
        reader_limit,
        limit,
        arrow_schema,
        batches
            .into_iter()
            .map(Ok::<_, datafusion::parquet::errors::ParquetError>),
    )
}

/// Project the Arrow schema already retained by Open without reading the
/// source again. The composing Session uses this when it registers a guarded
/// remote reader with DataFusion.
pub fn parquet_arrow_schema(current: &ParquetSubject) -> CommandResult<SchemaRef> {
    contained("Arrow schema read", || {
        ArrowReaderMetadata::try_new(Arc::clone(&current.metadata), ArrowReaderOptions::new())
            .map(|metadata| Arc::clone(metadata.schema()))
            .map_err(|error| format!("Could not prepare retained Parquet schema: {error}"))
    })
}

/// Adapt one caller-owned random source to parquet-rs while pinning metadata to
/// the complete Open-time structure snapshot. The returned reader exposes no
/// URL or object-store handle.
pub fn random_access_async_file_reader(
    current: &ParquetSubject,
    reader: Arc<dyn ParquetRandomAccess>,
) -> Box<dyn AsyncFileReader + Send> {
    Box::new(RandomAccessAsyncFileReader {
        reader,
        metadata: Arc::clone(&current.metadata),
    })
}

struct RandomAccessAsyncFileReader {
    reader: Arc<dyn ParquetRandomAccess>,
    metadata: Arc<ParquetMetaData>,
}

impl AsyncFileReader for RandomAccessAsyncFileReader {
    fn get_bytes(
        &mut self,
        range: std::ops::Range<u64>,
    ) -> BoxFuture<'_, ParquetResult<bytes::Bytes>> {
        async move {
            read_random_access_range(self.reader.as_ref(), range)
                .await
                .map_err(datafusion::parquet::errors::ParquetError::General)
        }
        .boxed()
    }

    fn get_byte_ranges(
        &mut self,
        ranges: Vec<std::ops::Range<u64>>,
    ) -> BoxFuture<'_, ParquetResult<Vec<bytes::Bytes>>> {
        async move {
            read_adjacent_ranges(self.reader.as_ref(), &ranges)
                .await
                .map_err(datafusion::parquet::errors::ParquetError::General)
        }
        .boxed()
    }

    fn get_metadata<'a>(
        &'a mut self,
        _options: Option<&'a ArrowReaderOptions>,
    ) -> BoxFuture<'a, ParquetResult<Arc<ParquetMetaData>>> {
        async move { Ok(Arc::clone(&self.metadata)) }.boxed()
    }
}

async fn read_adjacent_ranges(
    reader: &dyn ParquetRandomAccess,
    ranges: &[std::ops::Range<u64>],
) -> CommandResult<Vec<bytes::Bytes>> {
    let limit = reader.adjacent_range_limit();
    let mut replies = Vec::with_capacity(ranges.len());
    let mut remaining = ranges;
    while let Some(first) = remaining.first() {
        let mut end = first.end;
        let mut count = 1;
        if first.end > first.start && first.end <= reader.len() {
            for next in &remaining[1..] {
                if next.start != end
                    || next.end <= next.start
                    || next.end > reader.len()
                    || next.end - first.start > limit
                {
                    break;
                }
                end = next.end;
                count += 1;
            }
        }
        if count == 1 {
            replies.push(read_random_access_range(reader, first.clone()).await?);
        } else {
            let mut bytes = reader.read_range(first.start..end).await?;
            if bytes.len() as u64 != end - first.start {
                return Err("Parquet source returned a short coalesced byte range".to_owned());
            }
            for part in &remaining[..count] {
                // Every part fits in the exact Bytes length checked above.
                replies.push(bytes.split_to((part.end - part.start) as usize));
            }
        }
        remaining = &remaining[count..];
    }
    Ok(replies)
}

fn build_preview_response<I, Error>(
    current: &ParquetSubject,
    plan: PreviewReadPlan,
    start: u64,
    reader_limit: usize,
    limit: usize,
    schema: SchemaRef,
    batches: I,
) -> CommandResult<ParquetDataPreview>
where
    I: IntoIterator<Item = Result<RecordBatch, Error>>,
    Error: std::fmt::Display,
{
    let batches = batches
        .into_iter()
        .map(|batch| batch.map_err(|error| format!("Could not read Parquet data preview: {error}")))
        .collect::<CommandResult<Vec<_>>>()?;
    let read = batches.iter().map(RecordBatch::num_rows).sum::<usize>();
    if read > reader_limit {
        return Err("The Parquet preview reader returned more rows than its window".to_string());
    }
    let columns = schema
        .fields()
        .iter()
        .map(|field| PreviewColumn {
            name: field.name().clone(),
            data_type: field.data_type().to_string(),
            type_family: DataTypeFamily::of_arrow(field.data_type()),
        })
        .collect::<Vec<_>>();
    let row_group_ordinals =
        preview_row_group_ordinals(&current.metadata, plan.source_row_group, start, read)?;
    let page_ordinals = preview_page_ordinals(&plan.page_ownership, start, read)?;
    let page_row_offsets = preview_page_row_offsets(&plan.page_ownership, start, read)?;

    Ok(ParquetDataPreview::Rows {
        evidence_origin: "native",
        semantics: plan.semantics,
        offset: usize::try_from(start).unwrap_or(usize::MAX),
        limit,
        total: plan.scope_rows,
        columns,
        schema,
        batches,
        row_group_ordinals,
        page_ordinals,
        page_row_offsets,
        captured_leaf_columns: plan.captured_leaf_columns,
        total_leaf_columns: plan.total_leaf_columns,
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

fn preview_page_ordinals(
    ownership: &PreviewPageOwnership,
    start: u64,
    count: usize,
) -> CommandResult<Vec<Option<usize>>> {
    match ownership {
        PreviewPageOwnership::Unavailable => Ok(vec![None; count]),
        PreviewPageOwnership::Fixed(ordinal) => Ok(vec![Some(*ordinal); count]),
        PreviewPageOwnership::Ranges(ranges) => {
            let count = u64::try_from(count)
                .map_err(|_| "The requested Page evidence window is too large".to_string())?;
            let end = start
                .checked_add(count)
                .ok_or_else(|| "The requested Page evidence window overflows".to_string())?;
            Ok((start..end)
                .map(|row_index| {
                    let mut matching = ranges.iter().filter(|range| {
                        range.first_row_index <= row_index && row_index < range.row_end
                    });
                    let ordinal = matching.next().map(|range| range.ordinal);
                    if matching.next().is_some() {
                        None
                    } else {
                        ordinal
                    }
                })
                .collect())
        }
    }
}

fn preview_page_row_offsets(
    ownership: &PreviewPageOwnership,
    start: u64,
    count: usize,
) -> CommandResult<Vec<Option<u64>>> {
    match ownership {
        PreviewPageOwnership::Unavailable => Ok(vec![None; count]),
        PreviewPageOwnership::Fixed(_) => {
            let count = u64::try_from(count)
                .map_err(|_| "The requested Page-local window is too large".to_string())?;
            let end = start
                .checked_add(count)
                .ok_or_else(|| "The requested Page-local window overflows".to_string())?;
            Ok((start..end).map(Some).collect())
        }
        PreviewPageOwnership::Ranges(ranges) => {
            let count = u64::try_from(count)
                .map_err(|_| "The requested Page-local evidence window is too large".to_string())?;
            let end = start
                .checked_add(count)
                .ok_or_else(|| "The requested Page-local evidence window overflows".to_string())?;
            Ok((start..end)
                .map(|row_index| {
                    let mut matching = ranges.iter().filter(|range| {
                        range.first_row_index <= row_index && row_index < range.row_end
                    });
                    let offset = matching
                        .next()
                        .map(|range| row_index - range.first_row_index);
                    if matching.next().is_some() {
                        None
                    } else {
                        offset
                    }
                })
                .collect())
        }
    }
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
                page_ownership: PreviewPageOwnership::Unavailable,
                warnings: leaf_projection_warnings(all_leaf_columns.len()),
            }
        }
        ParquetPreviewScope::ColumnChunk { row_group, column } => {
            let group = row_group_metadata(metadata, *row_group)?;
            let chunk = column_chunk_metadata(group, *row_group, *column)?;
            reject_external_column_chunk(chunk, *row_group, *column)?;
            let inventory = cached_page_inventory(current, *row_group, *column)?;
            let page_ranges = inventory
                .pages
                .iter()
                .filter_map(|page| {
                    let first_row_index = page.first_row_index?;
                    let row_count = page.row_count?;
                    let row_end = first_row_index.checked_add(row_count)?;
                    page.preview_available.then_some(PreviewPageRange {
                        ordinal: page.ordinal,
                        first_row_index,
                        row_end,
                    })
                })
                .collect();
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
                page_ownership: PreviewPageOwnership::Ranges(page_ranges),
                warnings: inventory.warnings.clone(),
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
            let inventory = cached_page_inventory(current, *row_group, *column)?;
            let pages = &inventory.pages;
            let warnings = inventory.warnings.clone();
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
                page_ownership: PreviewPageOwnership::Fixed(*page),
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
            page_ownership: PreviewPageOwnership::Unavailable,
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

pub(crate) fn capture_page_inventories(
    current: &ParquetSubject,
    capture_file: &CaptureFile,
    policy: &ParquetOpenBudget,
    required: &mut RequiredRetention<'_>,
) -> CommandResult<CapturedPageInventories> {
    let aggregate_limit = usize::try_from(policy.pages)
        .map_err(|_| "Parquet Page budget does not fit this platform".to_string())?;
    let mut captured_pages = 0_usize;
    let mut header_bytes = 0_u64;
    let mut inventories = Vec::new();
    for (row_group, group) in current.metadata.row_groups().iter().enumerate() {
        required.check_live()?;
        let mut columns = Vec::new();
        for column in 0..group.num_columns() {
            required.check_live()?;
            let remaining = aggregate_limit.saturating_sub(captured_pages);
            let (pages, warnings) = scan_column_chunk_pages(
                current,
                capture_file,
                row_group,
                column,
                policy.page_header_bytes,
                remaining,
                required,
            )?;
            captured_pages = captured_pages
                .checked_add(pages.len())
                .ok_or_else(|| "Parquet aggregate physical Page count overflowed".to_string())?;
            header_bytes = pages.iter().try_fold(header_bytes, |total, page| {
                total.checked_add(page.header_bytes).ok_or_else(|| {
                    "Parquet aggregate Page-header byte count overflowed".to_string()
                })
            })?;
            columns.push(ParquetPageInventory { pages, warnings });
        }
        inventories.push(columns);
        required.complete_row_group()?;
    }
    Ok(CapturedPageInventories {
        inventories,
        header_bytes,
    })
}

pub(crate) async fn capture_page_inventories_from_random_access<Reader>(
    current: &ParquetSubject,
    reader: &Reader,
    policy: &ParquetOpenBudget,
) -> CommandResult<CapturedPageInventories>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    let aggregate_limit = usize::try_from(policy.pages)
        .map_err(|_| "Parquet Page budget does not fit this platform".to_string())?;
    let allowance = PageAllowance::new(aggregate_limit);
    let row_groups = current.metadata.row_groups();
    let chunks = row_groups
        .iter()
        .enumerate()
        .flat_map(|(row_group, group)| {
            (0..group.num_columns()).map(move |column| (row_group, column))
        });
    // Each Column Chunk is scanned in order, but several are in flight at
    // once so a remote source's per-read latency overlaps. Results keep
    // Column Chunk order, and the first failure in that order is reported.
    let concurrency = reader
        .concurrent_reads()
        .clamp(1, MAX_RANDOM_ACCESS_PAGE_SCANS);
    let allowance = &allowance;
    let scanned: Vec<(usize, Vec<ParquetPage>, Vec<String>)> =
        futures::stream::iter(chunks.map(|(row_group, column)| async move {
            scan_column_chunk_pages_from_random_access(
                current,
                reader,
                row_group,
                column,
                policy.page_header_bytes,
                allowance,
            )
            .await
            .map(|(pages, warnings)| (row_group, pages, warnings))
        }))
        .buffered(concurrency)
        .try_collect()
        .await?;

    let mut header_bytes = 0_u64;
    let mut inventories: Vec<Vec<ParquetPageInventory>> = row_groups
        .iter()
        .map(|group| Vec::with_capacity(group.num_columns()))
        .collect();
    for (row_group, pages, warnings) in scanned {
        header_bytes = pages.iter().try_fold(header_bytes, |total, page| {
            total
                .checked_add(page.header_bytes)
                .ok_or_else(|| "Parquet aggregate Page-header byte count overflowed".to_string())
        })?;
        inventories
            .get_mut(row_group)
            .ok_or_else(|| "Parquet Page inventory row group is out of range".to_string())?
            .push(ParquetPageInventory { pages, warnings });
    }
    Ok(CapturedPageInventories {
        inventories,
        header_bytes,
    })
}

/// The Open's aggregate physical Page allowance. Column Chunks scanned at once
/// take from it one Page at a time, so the limit holds across all of them.
struct PageAllowance {
    remaining: std::sync::atomic::AtomicUsize,
}

impl PageAllowance {
    fn new(limit: usize) -> Self {
        Self {
            remaining: std::sync::atomic::AtomicUsize::new(limit),
        }
    }

    fn remaining(&self) -> usize {
        self.remaining.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Takes one Page, or reports that the allowance is exhausted.
    fn take(&self) -> bool {
        self.remaining
            .fetch_update(
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
                |remaining| remaining.checked_sub(1),
            )
            .is_ok()
    }
}

/// How a remote Page-header scan sizes its reads within one Column Chunk.
///
/// A Column Chunk of at most `RANDOM_ACCESS_PAGE_SCAN_BLOCK_BYTES` costs one
/// request, as it did when every miss read a whole block: it is read whole
/// unless a consistent Offset Index shows that one window already reaches all
/// of its Page headers. In a larger Column Chunk, reads cover only Page-header
/// windows, extended across runs of small Pages. Page starts come from a
/// consistent Offset Index; without one, the dictionary Page's exact size or
/// the previous Page's size predicts the next Page. Windows are read-ahead
/// hints only: decoding still follows the Page headers themselves.
struct HeaderReadPlan<'a> {
    chunk_start: u64,
    chunk_end: u64,
    header_window: u64,
    /// Data Page starts from a retained Offset Index whose offsets increase
    /// strictly and lie inside the Column Chunk, at or after `chunk_start`.
    starts: Option<&'a [PageLocation]>,
    /// The dictionary Page's size, from the footer's two Page offsets.
    dictionary_bytes: Option<u64>,
    whole_chunk: bool,
}

impl<'a> HeaderReadPlan<'a> {
    fn new(
        chunk: &ColumnChunkMetaData,
        chunk_start: u64,
        chunk_end: u64,
        locations: Option<&'a [PageLocation]>,
        max_page_header_bytes: u64,
    ) -> Self {
        let dictionary_bytes = chunk
            .dictionary_page_offset()
            .and_then(|offset| u64::try_from(offset).ok())
            .filter(|offset| *offset == chunk_start)
            .and_then(|start| {
                u64::try_from(chunk.data_page_offset())
                    .ok()
                    .filter(|data| *data > start && *data < chunk_end)
                    .map(|data| data - start)
            });
        Self::from_parts(
            chunk_start,
            chunk_end,
            locations,
            dictionary_bytes,
            max_page_header_bytes,
        )
    }

    fn from_parts(
        chunk_start: u64,
        chunk_end: u64,
        locations: Option<&'a [PageLocation]>,
        dictionary_bytes: Option<u64>,
        max_page_header_bytes: u64,
    ) -> Self {
        let starts = locations.filter(|locations| {
            let mut previous = None;
            !locations.is_empty()
                && locations.iter().all(|location| {
                    let Ok(start) = u64::try_from(location.offset) else {
                        return false;
                    };
                    let increasing = previous.is_none_or(|previous| start > previous);
                    previous = Some(start);
                    increasing && start >= chunk_start && start < chunk_end
                })
        });
        let mut plan = Self {
            chunk_start,
            chunk_end,
            header_window: RANDOM_ACCESS_PAGE_HEADER_WINDOW_BYTES.min(max_page_header_bytes.max(1)),
            starts,
            dictionary_bytes,
            whole_chunk: false,
        };
        plan.whole_chunk = chunk_end.saturating_sub(chunk_start)
            <= RANDOM_ACCESS_PAGE_SCAN_BLOCK_BYTES
            && !plan
                .known_window(chunk_start)
                .is_some_and(|(_, reaches_every_start)| reaches_every_start);
        plan
    }

    /// Bytes to read at an uncached Page header at `position`, which follows
    /// a Page of `previous_page_bytes` in this Column Chunk.
    fn window(&self, position: u64, previous_page_bytes: Option<u64>) -> u64 {
        let available = self.chunk_end.saturating_sub(position);
        let window = if self.whole_chunk && position == self.chunk_start {
            available
        } else if let Some((window, _)) = self.known_window(position) {
            window
        } else if position == self.chunk_start
            && let Some(dictionary) = self.dictionary_bytes
        {
            // Read a small dictionary Page whole with the next Page header.
            if dictionary <= RANDOM_ACCESS_PAGE_COALESCE_BYTES {
                dictionary.saturating_add(self.header_window)
            } else {
                self.header_window
            }
        } else {
            match previous_page_bytes {
                Some(bytes) if bytes <= RANDOM_ACCESS_PAGE_COALESCE_BYTES => {
                    RANDOM_ACCESS_PAGE_SCAN_BLOCK_BYTES
                }
                _ => self.header_window,
            }
        };
        window.min(available).max(1)
    }

    /// The window from a known Page start, extended across the small Pages
    /// that follow it, and whether it reaches every later known Page start.
    /// `None` when `position` is not a known Page start.
    fn known_window(&self, position: u64) -> Option<(u64, bool)> {
        let locations = self.starts?;
        let first_later = locations.partition_point(|location| {
            u64::try_from(location.offset).is_ok_and(|offset| offset <= position)
        });
        let known = position == self.chunk_start
            || first_later
                .checked_sub(1)
                .and_then(|index| locations.get(index))
                .and_then(|location| u64::try_from(location.offset).ok())
                == Some(position);
        if !known {
            return None;
        }
        let mut end = position.saturating_add(self.header_window);
        let mut page_start = position;
        for location in &locations[first_later..] {
            let start = u64::try_from(location.offset).ok()?;
            let candidate = start.saturating_add(self.header_window);
            if start.saturating_sub(page_start) > RANDOM_ACCESS_PAGE_COALESCE_BYTES
                || candidate.saturating_sub(position) > RANDOM_ACCESS_PAGE_SCAN_BLOCK_BYTES
            {
                return Some((end - position, false));
            }
            end = candidate;
            page_start = start;
        }
        Some((end - position, true))
    }
}

fn cached_page_inventory(
    current: &ParquetSubject,
    row_group: usize,
    column: usize,
) -> CommandResult<&ParquetPageInventory> {
    let groups = &current.structure.page_inventories;
    let columns = groups.get(row_group).ok_or_else(|| {
        format!(
            "Row group {row_group} does not exist (file has {} row groups)",
            groups.len()
        )
    })?;
    columns.get(column).ok_or_else(|| {
        format!(
            "Column chunk {column} does not exist in row group {row_group} (row group has {} columns)",
            columns.len()
        )
    })
}

fn scan_column_chunk_pages(
    current: &ParquetSubject,
    capture_file: &CaptureFile,
    row_group: usize,
    column: usize,
    max_page_header_bytes: u64,
    max_pages: usize,
    required: &mut RequiredRetention<'_>,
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

    let mut file = capture_file.try_clone().map_err(|error| {
        format!("Could not clone opened Parquet subject for Page inspection: {error}")
    })?;
    let mut pages = Vec::new();
    let mut position = chunk_start;
    let mut data_page_ordinal = 0_usize;
    let mut derived_first_row = Some(0_u64);
    let flat_column = chunk.column_descr().max_rep_level() == 0;
    let row_group_rows = nonnegative_i64(group.num_rows());

    while position < chunk_end {
        required.check_live()?;
        if pages.len() >= max_pages {
            return Err(format!(
                "Open budget for aggregate Parquet physical Pages was exhausted while capturing row group {row_group}, column {column} (remaining allowance {max_pages})"
            ));
        }
        let header = read_page_header(&mut file, position, chunk_end, max_page_header_bytes);
        // Thrift may erase the underlying I/O error into a transport error.
        // Preserve a caller-owned cancellation/deadline/read-budget refusal.
        required.check_live()?;
        let (header_bytes, header) = header?;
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

        let page = ParquetPage {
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
        };
        required.retain(&page)?;
        pages.push(page);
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

async fn scan_column_chunk_pages_from_random_access<Reader>(
    current: &ParquetSubject,
    reader: &Reader,
    row_group: usize,
    column: usize,
    max_page_header_bytes: u64,
    allowance: &PageAllowance,
) -> CommandResult<(Vec<ParquetPage>, Vec<String>)>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    let allowance_at_start = allowance.remaining();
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

    let mut pages = Vec::new();
    let mut position = chunk_start;
    let mut data_page_ordinal = 0_usize;
    let mut derived_first_row = Some(0_u64);
    let flat_column = chunk.column_descr().max_rep_level() == 0;
    let row_group_rows = nonnegative_i64(group.num_rows());
    let mut page_headers = RandomAccessPageHeaderBlocks::new(reader, chunk_end);
    let plan = HeaderReadPlan::new(
        chunk,
        chunk_start,
        chunk_end,
        loaded_locations,
        max_page_header_bytes,
    );
    let mut previous_page_bytes = None;

    while position < chunk_end {
        if !allowance.take() {
            return Err(format!(
                "Open budget for aggregate Parquet physical Pages was exhausted while capturing row group {row_group}, column {column} (remaining allowance {allowance_at_start})"
            ));
        }
        let (header_bytes, header) = page_headers
            .read_header(position, max_page_header_bytes, || {
                plan.window(position, previous_page_bytes)
            })
            .await?;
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
        previous_page_bytes = Some(next - position);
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

struct RandomAccessPageHeaderBlocks<'a, Reader: ?Sized> {
    reader: &'a Reader,
    source_end: u64,
    buffered_start: Option<u64>,
    buffered: bytes::Bytes,
}

impl<'a, Reader> RandomAccessPageHeaderBlocks<'a, Reader>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    fn new(reader: &'a Reader, source_end: u64) -> Self {
        Self {
            reader,
            source_end,
            buffered_start: None,
            buffered: bytes::Bytes::new(),
        }
    }

    /// Decodes the Page header at `offset` from the buffered block when it
    /// holds the header, and otherwise reads `window()` bytes from `offset`,
    /// continuing up to the Page-header budget when the header is longer.
    async fn read_header(
        &mut self,
        offset: u64,
        max_page_header_bytes: u64,
        window: impl FnOnce() -> u64,
    ) -> CommandResult<(u64, PageHeader)> {
        let available = self
            .source_end
            .checked_sub(offset)
            .ok_or_else(|| "Parquet Page header offset is outside its Column Chunk".to_owned())?;
        let limit = available.min(max_page_header_bytes);
        if limit == 0 {
            return Err(format!(
                "Parquet Page header at byte {offset} has no readable bytes"
            ));
        }

        if let Some(buffered_start) = self.buffered_start {
            let buffered_end = buffered_start
                .checked_add(self.buffered.len() as u64)
                .ok_or_else(|| "Parquet Page-header scan buffer overflowed".to_owned())?;
            if (buffered_start..buffered_end).contains(&offset) {
                let local_start = usize::try_from(offset - buffered_start)
                    .map_err(|_| "Parquet Page-header scan offset is not addressable".to_owned())?;
                let cached_available = buffered_end - offset;
                let decode_bytes = usize::try_from(cached_available.min(limit))
                    .map_err(|_| "Parquet Page-header scan range is not addressable".to_owned())?;
                if let Some(decoded) = decode_page_header_prefix(
                    &self.buffered[local_start..local_start + decode_bytes],
                    offset,
                    max_page_header_bytes,
                )? {
                    return Ok(decoded);
                }
                if cached_available >= limit || buffered_end == self.source_end {
                    return Err(page_header_decode_limit_error(
                        offset,
                        max_page_header_bytes,
                    ));
                }
            }
        }

        let initial_bytes = available.min(window().max(1));
        let initial_end = offset
            .checked_add(initial_bytes)
            .ok_or_else(|| "Parquet Page-header scan range overflowed".to_owned())?;
        let first = self
            .reader
            .read_range(offset..initial_end)
            .await
            .map_err(|error| {
                format!("Could not read Parquet Page header at byte {offset}: {error}")
            })?;
        let expected = usize::try_from(initial_bytes)
            .map_err(|_| "Parquet Page-header scan range is not addressable".to_owned())?;
        if first.len() != expected {
            return Err(format!(
                "Parquet Page header at byte {offset} returned a short source range"
            ));
        }

        let mut buffered = BytesMut::from(first.as_ref());
        let mut requested = initial_bytes;
        loop {
            let decode_bytes = usize::try_from(requested.min(limit))
                .map_err(|_| "Parquet Page-header scan range is not addressable".to_owned())?;
            if let Some(decoded) =
                decode_page_header_prefix(&buffered[..decode_bytes], offset, max_page_header_bytes)?
            {
                self.buffered_start = Some(offset);
                self.buffered = buffered.freeze();
                return Ok(decoded);
            }
            if requested >= limit || requested == available {
                self.buffered_start = Some(offset);
                self.buffered = buffered.freeze();
                return Err(page_header_decode_limit_error(
                    offset,
                    max_page_header_bytes,
                ));
            }

            let next_requested = requested
                .saturating_add(RANDOM_ACCESS_PAGE_SCAN_BLOCK_BYTES)
                .min(limit)
                .min(available);
            let next_end = offset
                .checked_add(next_requested)
                .ok_or_else(|| "Parquet Page-header scan range overflowed".to_owned())?;
            let continuation = self
                .reader
                .read_range(offset + requested..next_end)
                .await
                .map_err(|error| {
                    format!("Could not read Parquet Page header at byte {offset}: {error}")
                })?;
            let expected = usize::try_from(next_requested - requested)
                .map_err(|_| "Parquet Page-header scan range is not addressable".to_owned())?;
            if continuation.len() != expected {
                return Err(format!(
                    "Parquet Page header at byte {offset} returned a short source range"
                ));
            }
            buffered.extend_from_slice(&continuation);
            requested = next_requested;
        }
    }
}

fn decode_page_header_prefix(
    bytes: &[u8],
    offset: u64,
    max_page_header_bytes: u64,
) -> CommandResult<Option<(u64, PageHeader)>> {
    let cursor = Cursor::new(bytes);
    let mut tracked = CountingRead {
        inner: cursor,
        bytes: 0,
    };
    let decoded = crate::page_header::decode(&mut tracked, max_page_header_bytes);
    let Ok(header) = decoded else {
        return Ok(None);
    };
    if tracked.bytes == 0 || tracked.bytes > max_page_header_bytes {
        return Err(format!(
            "Parquet Page header at byte {offset} exceeds the {max_page_header_bytes}-byte header limit"
        ));
    }
    Ok(Some((tracked.bytes, header)))
}

fn page_header_decode_limit_error(offset: u64, max_page_header_bytes: u64) -> String {
    format!(
        "Could not decode Parquet Page header at byte {offset} within the {max_page_header_bytes}-byte header limit"
    )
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
            "Column chunk {column} in row group {row_group} references external file `{path}`; Prisena does not follow external Column Chunk files"
        ));
    }
    Ok(())
}

fn read_page_header(
    file: &mut (impl Read + Seek),
    offset: u64,
    source_end: u64,
    max_page_header_bytes: u64,
) -> CommandResult<(u64, PageHeader)> {
    let available = source_end
        .checked_sub(offset)
        .ok_or_else(|| "Parquet Page header offset is outside its source range".to_owned())?;
    let limit = available.min(max_page_header_bytes);
    if limit == 0 {
        return Err(page_header_decode_limit_error(
            offset,
            max_page_header_bytes,
        ));
    }
    file.seek(SeekFrom::Start(offset)).map_err(|error| {
        format!("Could not seek to Parquet Page header at byte {offset}: {error}")
    })?;

    // Most headers fit in this stack prefix. Delivery includes any payload or
    // following-header bytes read ahead, while CountingRead measures only the
    // bytes Thrift consumes. A long/short-read header continues through the same
    // protocol state and source position, without rereading the prefix. The
    // continuation buffers small reads in 256-byte blocks; Take stays inside
    // that buffer so its actual prefetch cannot exceed either source bound.
    let mut prefix = [0_u8; 64];
    let requested = limit.min(prefix.len() as u64) as usize;
    let delivered = loop {
        match file.read(&mut prefix[..requested]) {
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            result => break result,
        }
    }
    .map_err(|error| format!("Could not read Parquet Page header at byte {offset}: {error}"))?;
    let continuation = BufReader::with_capacity(256, file.take(limit - delivered as u64));
    let limited = Cursor::new(&prefix[..delivered]).chain(continuation);
    let mut tracked = CountingRead {
        inner: limited,
        bytes: 0,
    };
    let header = crate::page_header::decode(&mut tracked, max_page_header_bytes).map_err(|error| {
        format!(
            "Could not decode Parquet Page header at byte {offset} within the {max_page_header_bytes}-byte header limit: {error}"
        )
    })?;
    if tracked.bytes == 0 || tracked.bytes > max_page_header_bytes {
        return Err(format!(
            "Parquet Page header at byte {offset} exceeds the {max_page_header_bytes}-byte header limit"
        ));
    }
    Ok((tracked.bytes, header))
}

async fn read_page_header_from_random_access<Reader>(
    reader: &Reader,
    offset: u64,
    source_end: u64,
    max_page_header_bytes: u64,
) -> CommandResult<(u64, PageHeader)>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    let available = source_end
        .checked_sub(offset)
        .ok_or_else(|| "Parquet Page header offset is outside its Column Chunk".to_owned())?;
    let limit = available.min(max_page_header_bytes);
    if limit == 0 {
        return Err(format!(
            "Parquet Page header at byte {offset} has no readable bytes"
        ));
    }

    let mut buffered = BytesMut::new();
    let mut requested = 0_u64;
    let mut next_size = 256_u64.min(limit);
    loop {
        let next_end = offset
            .checked_add(next_size)
            .ok_or_else(|| "Parquet Page header range overflowed".to_owned())?;
        let chunk = reader
            .read_range(offset + requested..next_end)
            .await
            .map_err(|error| {
                format!("Could not read Parquet Page header at byte {offset}: {error}")
            })?;
        let expected = usize::try_from(next_size - requested)
            .map_err(|_| "Parquet Page header range is not addressable".to_owned())?;
        if chunk.len() != expected {
            return Err(format!(
                "Parquet Page header at byte {offset} returned a short source range"
            ));
        }
        buffered.extend_from_slice(&chunk);
        requested = next_size;

        let cursor = Cursor::new(buffered.as_ref());
        let mut tracked = CountingRead {
            inner: cursor,
            bytes: 0,
        };
        let decoded = crate::page_header::decode(&mut tracked, max_page_header_bytes);
        if let Ok(header) = decoded {
            if tracked.bytes == 0 || tracked.bytes > max_page_header_bytes {
                return Err(format!(
                    "Parquet Page header at byte {offset} exceeds the {max_page_header_bytes}-byte header limit"
                ));
            }
            return Ok((tracked.bytes, header));
        }
        if requested == limit {
            return Err(format!(
                "Could not decode Parquet Page header at byte {offset} within the {max_page_header_bytes}-byte header limit"
            ));
        }
        next_size = requested.saturating_mul(2).min(limit);
    }
}

struct CountingRead<R> {
    inner: R,
    bytes: u64,
}

impl<R: Read> Read for CountingRead<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        // Thrift's varint reader uses Read directly rather than read_exact,
        // so it does not retry an interrupted continuation itself.
        let read = loop {
            match self.inner.read(buffer) {
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                result => break result?,
            }
        };
        self.bytes = self.bytes.saturating_add(read as u64);
        Ok(read)
    }
}

fn page_kind(header: &PageHeader) -> ParquetPageKind {
    match header.type_ {
        PageType::DICTIONARY_PAGE => ParquetPageKind::Dictionary,
        PageType::DATA_PAGE => ParquetPageKind::DataPageV1,
        PageType::DATA_PAGE_V2 => ParquetPageKind::DataPageV2,
        PageType::INDEX_PAGE => ParquetPageKind::Index,
        _ => ParquetPageKind::Unknown,
    }
}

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
    crate::page_header::encoding_name(encoding).unwrap_or("UNKNOWN")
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

/// A Preview as JSON with its rows rendered as display text, for assertions
/// that compare windows value by value.
#[cfg(test)]
pub(crate) fn preview_json(preview: &ParquetDataPreview) -> serde_json::Value {
    use datafusion::arrow::array::Array;
    use datafusion::arrow::util::display::array_value_to_string;

    let mut json = serde_json::to_value(preview).expect("Preview metadata should serialize");
    if let ParquetDataPreview::Rows { batches, .. } = preview {
        let rows = batches
            .iter()
            .flat_map(|batch| {
                (0..batch.num_rows()).map(move |row| {
                    batch
                        .columns()
                        .iter()
                        .map(|column| {
                            if column.is_null(row) {
                                serde_json::Value::Null
                            } else {
                                serde_json::Value::String(
                                    array_value_to_string(column.as_ref(), row)
                                        .expect("Preview value should render"),
                                )
                            }
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>();
        json["rows"] = serde_json::json!(rows);
    }
    json
}

#[cfg(test)]
mod tests {
    use super::*;

    const KIB: u64 = 1_024;
    const MIB: u64 = 1_024 * 1_024;

    fn page_starts(offsets: &[i64]) -> Vec<PageLocation> {
        offsets
            .iter()
            .map(|offset| PageLocation {
                offset: *offset,
                compressed_page_size: 1,
                first_row_index: 0,
            })
            .collect()
    }

    #[test]
    fn header_read_plan_keeps_one_request_for_every_small_column_chunk() {
        // Without an Offset Index, a 70 KiB chunk of a 40 KiB dictionary Page
        // and a 30 KiB data Page is read whole: one request, as before.
        let plan =
            HeaderReadPlan::from_parts(1_000, 1_000 + 70 * KIB, None, Some(40 * KIB), 65_536);
        assert_eq!(plan.window(1_000, None), 70 * KIB);

        // A consistent Offset Index that puts every header in one window
        // reads only that window.
        let single = page_starts(&[1_000]);
        let plan =
            HeaderReadPlan::from_parts(1_000, 1_000 + 900 * KIB, Some(&single), None, 65_536);
        assert_eq!(plan.window(1_000, None), 16 * KIB);
        let dictionary = page_starts(&[1_000 + 40 * KIB as i64]);
        let plan = HeaderReadPlan::from_parts(
            1_000,
            1_000 + 70 * KIB,
            Some(&dictionary),
            Some(40 * KIB),
            65_536,
        );
        assert_eq!(plan.window(1_000, None), 56 * KIB);

        // When one window cannot reach every header, the chunk is read whole.
        let large = page_starts(&[0, 100 * KIB as i64, 200 * KIB as i64]);
        let plan = HeaderReadPlan::from_parts(0, 300 * KIB, Some(&large), None, 65_536);
        assert_eq!(plan.window(0, None), 300 * KIB);
    }

    #[test]
    fn header_read_plan_reads_header_windows_in_large_column_chunks() {
        let chunk_end = 8 * MIB;
        // Known large Pages: one header window each.
        let large = page_starts(&[0, 512 * KIB as i64, MIB as i64, 1_536 * KIB as i64]);
        let plan = HeaderReadPlan::from_parts(0, chunk_end, Some(&large), None, 65_536);
        assert_eq!(plan.window(0, None), 16 * KIB);
        assert_eq!(plan.window(MIB, Some(512 * KIB)), 16 * KIB);
        // Known small Pages: one window across the run, at most one block.
        let small = (0..200)
            .map(|page| page * 10 * KIB as i64)
            .collect::<Vec<_>>();
        let small = page_starts(&small);
        let plan = HeaderReadPlan::from_parts(0, chunk_end, Some(&small), None, 65_536);
        assert_eq!(plan.window(0, None), 1_000 * KIB + 16 * KIB);

        // Without an Offset Index: the dictionary Page's exact size, then the
        // previous Page's size, predicts the next read.
        let plan = HeaderReadPlan::from_parts(0, chunk_end, None, Some(40 * KIB), 65_536);
        assert_eq!(plan.window(0, None), 56 * KIB);
        let plan = HeaderReadPlan::from_parts(0, chunk_end, None, Some(200 * KIB), 65_536);
        assert_eq!(plan.window(0, None), 16 * KIB);
        assert_eq!(plan.window(200 * KIB, Some(200 * KIB)), 16 * KIB);
        assert_eq!(plan.window(400 * KIB, Some(30 * KIB)), MIB);
        let plan = HeaderReadPlan::from_parts(0, chunk_end, None, None, 65_536);
        assert_eq!(plan.window(0, None), 16 * KIB);
        // No read passes the Column Chunk's end or a smaller header budget.
        assert_eq!(plan.window(chunk_end - 100, Some(1)), 100);
        let narrow = HeaderReadPlan::from_parts(0, chunk_end, None, None, 4_096);
        assert_eq!(narrow.window(0, None), 4_096);
    }

    #[test]
    fn header_read_plan_ignores_inconsistent_offset_indexes() {
        let chunk_start = 64 * KIB;
        let chunk_end = 4 * MIB;
        for offsets in [
            vec![-1, 128 * KIB as i64],
            vec![256 * KIB as i64, 128 * KIB as i64],
            vec![128 * KIB as i64, 128 * KIB as i64],
            vec![0, 128 * KIB as i64],
            vec![128 * KIB as i64, chunk_end as i64],
            vec![],
        ] {
            let locations = page_starts(&offsets);
            let plan =
                HeaderReadPlan::from_parts(chunk_start, chunk_end, Some(&locations), None, 65_536);
            assert!(plan.starts.is_none(), "{offsets:?}");
            assert_eq!(plan.window(chunk_start, None), 16 * KIB);
            assert_eq!(plan.window(chunk_start + 100 * KIB, Some(10 * KIB)), MIB);
        }
        // A consistent index whose offsets miss the scanned Page falls back
        // to the previous Page's size.
        let locations = page_starts(&[chunk_start as i64, (chunk_start + 300 * KIB) as i64]);
        let plan =
            HeaderReadPlan::from_parts(chunk_start, chunk_end, Some(&locations), None, 65_536);
        assert!(plan.known_window(chunk_start + 7).is_none());
        assert_eq!(plan.window(chunk_start + 7, Some(7)), MIB);
        assert_eq!(plan.window(chunk_start + 7, Some(300 * KIB)), 16 * KIB);
    }

    #[tokio::test]
    async fn random_access_header_continues_past_a_short_window_for_a_long_header() {
        use std::ops::Range;
        use std::sync::Mutex;

        struct RecordingMemory {
            bytes: Vec<u8>,
            calls: Mutex<Vec<Range<u64>>>,
        }

        impl ParquetRandomAccess for RecordingMemory {
            fn len(&self) -> u64 {
                self.bytes.len() as u64
            }

            fn read_range(&self, range: Range<u64>) -> crate::ParquetRangeFuture<'_> {
                Box::pin(async move {
                    self.calls.lock().unwrap().push(range.clone());
                    Ok(bytes::Bytes::copy_from_slice(
                        &self.bytes[range.start as usize..range.end as usize],
                    ))
                })
            }
        }

        let header = encoded_test_header(40_000);
        let mut bytes = header.clone();
        bytes.extend([0xab; 128]);
        let reader = RecordingMemory {
            bytes,
            calls: Mutex::default(),
        };
        let total = reader.len();
        let mut blocks = RandomAccessPageHeaderBlocks::new(&reader, total);
        let (header_bytes, decoded) = blocks.read_header(0, 65_536, || 16 * KIB).await.unwrap();
        assert_eq!(header_bytes, header.len() as u64);
        assert_eq!(decoded.compressed_page_size, 128);
        assert_eq!(
            reader.calls.into_inner().unwrap(),
            [0..16 * KIB, 16 * KIB..total]
        );
    }

    #[tokio::test]
    async fn adjacent_reads_share_one_bounded_read_and_preserve_each_requested_slice() {
        use std::ops::Range;
        use std::sync::Mutex;

        struct RecordingReader {
            calls: Mutex<Vec<Range<u64>>>,
        }

        impl ParquetRandomAccess for RecordingReader {
            fn len(&self) -> u64 {
                32
            }

            fn adjacent_range_limit(&self) -> u64 {
                8
            }

            fn read_range(&self, range: Range<u64>) -> crate::ParquetRangeFuture<'_> {
                Box::pin(async move {
                    self.calls.lock().unwrap().push(range.clone());
                    Ok(range.map(|offset| offset as u8).collect::<Vec<_>>().into())
                })
            }
        }

        let reader = RecordingReader {
            calls: Mutex::default(),
        };
        let requested = [0..4, 4..8, 8..11, 20..23, 23..26, 19..20];
        let results = read_adjacent_ranges(&reader, &requested).await.unwrap();
        for (range, bytes) in requested.into_iter().zip(results) {
            assert_eq!(
                bytes.as_ref(),
                range.map(|offset| offset as u8).collect::<Vec<_>>()
            );
        }
        assert_eq!(
            reader.calls.into_inner().unwrap(),
            [0..8, 8..11, 20..26, 19..20]
        );
    }

    fn encoded_test_header(statistic_bytes: usize) -> Vec<u8> {
        use polars_parquet_format::{DataPageHeader, Encoding, Statistics};
        let statistics = (statistic_bytes > 0).then(|| Statistics {
            max: None,
            min: None,
            null_count: Some(0),
            distinct_count: None,
            max_value: Some(vec![b'x'; statistic_bytes]),
            min_value: None,
            is_max_value_exact: Some(true),
            is_min_value_exact: None,
        });
        let header = PageHeader::new(
            PageType::DATA_PAGE,
            128,
            128,
            None,
            DataPageHeader::new(1, Encoding::PLAIN, Encoding::RLE, Encoding::RLE, statistics),
            None,
            None,
            None,
        );
        let mut bytes = Vec::new();
        header
            .write_to_out_protocol(
                &mut polars_parquet_format::thrift::protocol::TCompactOutputProtocol::new(
                    &mut bytes,
                ),
            )
            .expect("encode a native Page header");
        bytes
    }

    #[test]
    fn page_header_preserves_raw_crc_and_statistics_exactness() {
        let mut header =
            crate::page_header::decode(Cursor::new(encoded_test_header(32)), 65_536).unwrap();
        header.crc = Some(-1);
        let mut bytes = Vec::new();
        header
            .write_to_out_protocol(
                &mut polars_parquet_format::thrift::protocol::TCompactOutputProtocol::new(
                    &mut bytes,
                ),
            )
            .unwrap();
        let mut source = Cursor::new(&bytes);
        let (consumed, decoded) =
            read_page_header(&mut source, 0, bytes.len() as u64, 65_536).unwrap();
        assert_eq!(consumed, bytes.len() as u64);
        assert_eq!(decoded.crc, Some(-1));
        let stats = decoded.data_page_header.unwrap().statistics.unwrap();
        assert_eq!(stats.is_max_value_exact, Some(true));
        assert_eq!(stats.max_value.unwrap(), vec![b'x'; 32]);
    }

    #[test]
    fn header_fields_come_from_the_window_only_when_it_holds_the_header_read() {
        let bytes = encoded_test_header(32);
        let checked = crate::page_header::decode(Cursor::new(&bytes), 65_536).unwrap();
        let length = bytes.len() as u64;
        let window = [bytes.as_slice(), &[0xaa; 8]].concat();
        let Some(PageHeaderFields::Recorded { fields }) =
            page_header_fields(&window, length, &checked)
        else {
            panic!("the window holds the whole header");
        };
        assert_eq!(fields.iter().map(|field| field.length).sum::<u64>(), length);

        assert_eq!(
            page_header_fields(&bytes[..bytes.len() - 1], length, &checked),
            Some(PageHeaderFields::Unrecorded {
                message: "The header runs past the first window".into()
            })
        );
        // Bytes that are another header, or no header, mean the Page changed
        // between the two reads.
        let other = encoded_test_header(31);
        assert_eq!(
            page_header_fields(&other, other.len() as u64, &checked),
            None
        );
        assert_eq!(page_header_fields(&[0xff; 64], length, &checked), None);
    }

    #[test]
    fn page_header_skips_forward_binary_fields_without_requiring_utf8() {
        for extension in [
            vec![0x48, 2, 0xff, 0xfe],          // Unknown field 9: binary.
            vec![0x4c, 0x18, 2, 0xff, 0xfe, 0], // Nested unknown binary.
        ] {
            let mut bytes = encoded_test_header(0);
            assert_eq!(bytes.pop(), Some(0)); // Replace the outer STOP.
            bytes.extend(extension);
            bytes.push(0);
            let mut source = Cursor::new(&bytes);
            let (consumed, header) =
                read_page_header(&mut source, 0, bytes.len() as u64, bytes.len() as u64).unwrap();
            assert_eq!(consumed, bytes.len() as u64);
            assert_eq!(page_kind(&header), ParquetPageKind::DataPageV1);
            assert_eq!(header.data_page_header.unwrap().num_values, 1);
        }
    }

    #[test]
    fn page_header_rejects_hostile_binary_and_collection_allocations() {
        for extension in [vec![0x48], vec![0x49, 0xfc]] {
            let mut bytes = encoded_test_header(0);
            bytes.pop();
            bytes.extend(extension);
            // u32::MAX declared bytes / list elements, with no such payload.
            bytes.extend([0xff, 0xff, 0xff, 0xff, 0x0f, 0]);
            let mut source = Cursor::new(&bytes);
            let error = read_page_header(&mut source, 0, bytes.len() as u64, 65_536).unwrap_err();
            assert!(error.contains("message too long"), "{error}");
            assert!(source.position() <= bytes.len() as u64);
        }
        assert!(crate::page_header::decode(Cursor::new([]), u64::MAX).is_err());
    }

    #[test]
    fn page_header_accepts_dense_forward_structs_and_bounds_unknown_nesting() {
        let mut bytes = encoded_test_header(0);
        bytes.pop();
        bytes.extend([0x49, 0xfc, 100]); // Unknown list of 100 empty structs.
        bytes.extend([0; 100]);
        bytes.push(0);
        let mut source = Cursor::new(&bytes);
        assert!(read_page_header(&mut source, 0, bytes.len() as u64, bytes.len() as u64).is_ok());

        let mut bytes = encoded_test_header(0);
        bytes.pop();
        bytes.push(0x4c);
        bytes.extend([0x1c; 65]);
        bytes.extend([0; 67]);
        let mut source = Cursor::new(&bytes);
        let error = read_page_header(&mut source, 0, bytes.len() as u64, 65_536).unwrap_err();
        assert!(error.contains("maximum skip depth reached"), "{error}");
    }

    struct ObservedHeaderSource {
        bytes: Cursor<Vec<u8>>,
        reads: Vec<(u64, usize, usize)>,
        seeks: Vec<SeekFrom>,
        max_read: usize,
        interrupt_at: Vec<u64>,
    }

    impl ObservedHeaderSource {
        fn new(bytes: Vec<u8>) -> Self {
            Self {
                bytes: Cursor::new(bytes),
                reads: Vec::new(),
                seeks: Vec::new(),
                max_read: usize::MAX,
                interrupt_at: Vec::new(),
            }
        }

        fn delivered(&self) -> usize {
            self.reads.iter().map(|read| read.2).sum()
        }
    }

    impl Read for ObservedHeaderSource {
        fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
            let start = self.bytes.position();
            if let Some(index) = self.interrupt_at.iter().position(|offset| *offset == start) {
                self.interrupt_at.remove(index);
                return Err(std::io::Error::from(std::io::ErrorKind::Interrupted));
            }
            let capacity = output.len().min(self.max_read);
            let delivered = self.bytes.read(&mut output[..capacity])?;
            self.reads.push((start, output.len(), delivered));
            Ok(delivered)
        }
    }

    impl Seek for ObservedHeaderSource {
        fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
            self.seeks.push(from);
            self.bytes.seek(from)
        }
    }

    #[test]
    fn local_page_header_reads_one_prefix_but_reports_only_consumed_header_bytes() {
        let header = encoded_test_header(0);
        assert!(header.len() < 64);
        let mut bytes = header.clone();
        bytes.extend_from_slice(&[0x55; 128]);
        let mut source = ObservedHeaderSource::new(bytes);
        let source_end = source.bytes.get_ref().len() as u64;
        let (consumed, decoded) = read_page_header(&mut source, 0, source_end, 65_536).unwrap();
        assert_eq!(consumed, header.len() as u64);
        assert_eq!(decoded.data_page_header.unwrap().num_values, 1);
        assert_eq!(
            source.reads.len(),
            1,
            "a short header needs one source read"
        );
        assert_eq!(
            source.delivered(),
            64,
            "delivery includes bounded read-ahead"
        );
    }

    #[test]
    fn local_page_header_continues_long_headers_without_rereading_the_prefix() {
        let header = encoded_test_header(256);
        assert!((65..=320).contains(&header.len()));
        let mut bytes = header.clone();
        bytes.extend_from_slice(&[0x55; 128]);
        let source_end = bytes.len() as u64;
        let mut source = ObservedHeaderSource::new(bytes);
        let (consumed, decoded) = read_page_header(&mut source, 0, source_end, 65_536).unwrap();
        assert_eq!(consumed, header.len() as u64);
        assert_eq!(
            decoded
                .data_page_header
                .unwrap()
                .statistics
                .unwrap()
                .max_value
                .unwrap()
                .len(),
            256
        );
        assert_eq!(source.reads[0], (0, 64, 64));
        assert_eq!(
            source.reads.len(),
            2,
            "one prefix and one buffered continuation"
        );
        assert!(source.delivered() >= header.len());
        assert!(source.delivered() < header.len() + 256);
        assert!(source.delivered() as u64 <= source_end);
        assert_eq!(source.seeks, vec![SeekFrom::Start(0)]);
        for pair in source.reads.windows(2) {
            assert_eq!(pair[1].0, pair[0].0 + pair[0].2 as u64);
        }
    }

    #[test]
    fn local_page_header_buffers_tail_within_its_exact_source_and_budget() {
        let header = encoded_test_header(256);
        let mut bytes = header.clone();
        bytes.extend_from_slice(&[0x55; 512]);
        // A long Header Detail must never prefetch its payload.
        let mut detail = ObservedHeaderSource::new(bytes.clone());
        let (consumed, _) = read_page_header(&mut detail, 0, header.len() as u64, 65_536).unwrap();
        assert_eq!(consumed, header.len() as u64);
        assert_eq!(detail.delivered(), header.len());
        assert_eq!(detail.bytes.position(), header.len() as u64);

        // These limits lie inside the buffered tail. Take outside BufReader
        // would still overread the source even though parsing eventually fails.
        for (source_end, header_limit) in [(85, 65_536), (bytes.len() as u64, 90)] {
            let mut source = ObservedHeaderSource::new(bytes.clone());
            assert!(read_page_header(&mut source, 0, source_end, header_limit).is_err());
            assert_eq!(source.bytes.position(), source_end.min(header_limit));
        }
    }

    #[test]
    fn local_page_header_handles_large_statistics_and_an_interrupted_tail_refill() {
        let header = encoded_test_header(1_024);
        assert!(header.len() > 320);
        let mut bytes = header.clone();
        bytes.extend_from_slice(&[0x55; 512]);
        let source_end = bytes.len() as u64;
        let mut source = ObservedHeaderSource::new(bytes);
        source.interrupt_at = vec![64];
        let (consumed, decoded) = read_page_header(&mut source, 0, source_end, 65_536).unwrap();
        assert_eq!(consumed, header.len() as u64);
        assert_eq!(
            decoded
                .data_page_header
                .unwrap()
                .statistics
                .unwrap()
                .max_value
                .unwrap()
                .len(),
            1_024
        );
        assert!(source.interrupt_at.is_empty());
        assert_eq!(source.seeks, vec![SeekFrom::Start(0)]);
        assert!(source.delivered() >= header.len());
        assert!(source.delivered() < header.len() + 256);
        for pair in source.reads.windows(2) {
            assert_eq!(pair[1].0, pair[0].0 + pair[0].2 as u64);
        }
    }

    #[test]
    fn local_page_header_accepts_a_short_prefix_read_and_rejects_truncation() {
        let header = encoded_test_header(0);
        let mut source = ObservedHeaderSource::new(header.clone());
        source.max_read = 3;
        let (consumed, _) = read_page_header(&mut source, 0, header.len() as u64, 65_536).unwrap();
        assert_eq!(consumed, header.len() as u64);
        assert_eq!(source.reads[0].2, 3);
        assert_eq!(source.delivered(), header.len());
        assert_eq!(source.seeks, vec![SeekFrom::Start(0)]);

        let mut source = ObservedHeaderSource::new(header[..header.len() - 1].to_vec());
        assert!(read_page_header(&mut source, 0, header.len() as u64, 65_536).is_err());
        assert_eq!(source.delivered(), header.len() - 1);
    }

    #[test]
    fn local_page_header_retries_interrupted_prefix_and_continuation() {
        let header = encoded_test_header(0);
        let mut source = ObservedHeaderSource::new(header.clone());
        source.max_read = 1;
        source.interrupt_at = vec![0, 1];
        let (consumed, _) = read_page_header(&mut source, 0, header.len() as u64, 65_536).unwrap();
        assert_eq!(consumed, header.len() as u64);
        assert_eq!(source.delivered(), header.len());
        assert!(source.interrupt_at.is_empty());
        assert_eq!(source.seeks, vec![SeekFrom::Start(0)]);
    }

    #[test]
    fn local_page_header_read_ahead_respects_source_end_and_header_budget() {
        let header = encoded_test_header(0);
        let mut bytes = header.clone();
        bytes.extend_from_slice(&[0x55; 128]);
        // Detail knows the exact retained header end; it must not read payload.
        let mut detail = ObservedHeaderSource::new(bytes.clone());
        assert!(read_page_header(&mut detail, 0, header.len() as u64, 65_536).is_ok());
        assert_eq!(detail.reads, vec![(0, header.len(), header.len())]);

        for (source_end, header_limit) in [
            ((header.len() - 1) as u64, 65_536),
            (bytes.len() as u64, (header.len() - 1) as u64),
        ] {
            let mut source = ObservedHeaderSource::new(bytes.clone());
            assert!(read_page_header(&mut source, 0, source_end, header_limit).is_err());
            assert!(source.bytes.position() <= source_end.min(header_limit));
        }
        for (offset, source_end, header_limit) in [(0, 0, 64), (2, 1, 64), (0, 64, 0)] {
            let mut source = ObservedHeaderSource::new(bytes.clone());
            assert!(read_page_header(&mut source, offset, source_end, header_limit).is_err());
            assert!(source.reads.is_empty());
            assert!(source.seeks.is_empty());
        }
    }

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

    /// The Preview column's family rides beside its label under the name
    /// the frontend resolves the mark from.
    #[test]
    fn a_preview_column_serialises_its_family_beside_its_label() {
        let column = PreviewColumn {
            name: "value".to_string(),
            data_type: "Utf8".to_string(),
            type_family: DataTypeFamily::Text,
        };
        let json = serde_json::to_value(column).expect("preview column should serialize");
        assert_eq!(json["type"], "Utf8");
        assert_eq!(json["typeFamily"], "text");
    }

    #[test]
    fn page_ownership_mapping_never_guesses_across_gaps_or_overlaps() {
        let ownership = PreviewPageOwnership::Ranges(vec![
            PreviewPageRange {
                ordinal: 0,
                first_row_index: 0,
                row_end: 2,
            },
            PreviewPageRange {
                ordinal: 1,
                first_row_index: 3,
                row_end: 5,
            },
            PreviewPageRange {
                ordinal: 2,
                first_row_index: 4,
                row_end: 6,
            },
        ]);

        assert_eq!(
            preview_page_ordinals(&ownership, 0, 7).unwrap(),
            vec![Some(0), Some(0), None, Some(1), None, Some(2), None]
        );
        assert_eq!(
            preview_page_row_offsets(&ownership, 0, 7).unwrap(),
            vec![Some(0), Some(1), None, Some(0), None, Some(1), None]
        );
    }

    #[test]
    fn byte_displays_and_payload_prefixes_are_strictly_bounded() {
        let bytes = vec![0xab; 1_024];
        let (display, truncated) = bounded_bytes(&bytes);
        assert!(truncated);
        assert_eq!(display.len(), MAX_PAGE_DETAIL_VALUE_DISPLAY_CHARS);
        assert!(display.starts_with("0xabab"));

        let section = page_payload_section(
            PagePayloadSectionKind::EncodedValues,
            Some("PLAIN".to_string()),
            7,
            &bytes,
        )
        .expect("bounded Page payload section should build");
        assert_eq!(section.sampled_bytes, MAX_PAGE_DETAIL_PREFIX_BYTES);
        assert_eq!(
            section.encoded_prefix_hex.len(),
            MAX_PAGE_DETAIL_PREFIX_BYTES * 2
        );
        assert!(section.sample_truncated);
    }

    fn encoded(values: &'static [u8], dictionary_entries: Option<u32>) -> DictionaryIndexSource {
        DictionaryIndexSource::Encoded {
            values: bytes::Bytes::from_static(values),
            dictionary_entries,
        }
    }

    #[test]
    fn a_dictionary_index_stream_decodes_only_as_one_valid_index_per_present_value() {
        // Width 1, an RLE run of two 1s, into a two-entry dictionary.
        let (indices, kept) = page_dictionary_indices(&encoded(&[1, 4, 1], Some(2)), 2);
        assert!(matches!(
            indices,
            PageDictionaryIndices::Decoded { bit_width: 1 }
        ));
        assert_eq!(kept, [1, 1]);

        let (indices, kept) = page_dictionary_indices(&DictionaryIndexSource::NotEncoded, 2);
        assert!(matches!(indices, PageDictionaryIndices::NotEncoded));
        assert!(kept.is_empty());

        // An index past the dictionary, fewer indices than present values, a
        // stream without its width, a dictionary whose size is unknown and a
        // value stream the layout does not place are all stated, never guessed.
        for (source, present, code, reason) in [
            (
                encoded(&[2, 4, 2], Some(2)),
                2,
                "pageDictionaryIndicesInvalid",
                "dictionary-index-range",
            ),
            (
                encoded(&[1, 2, 1], Some(2)),
                2,
                "pageDictionaryIndicesInvalid",
                "hybrid-value-count",
            ),
            (
                encoded(&[1, 4, 1, 2, 1], Some(2)),
                2,
                "pageDictionaryIndicesInvalid",
                "hybrid-extra-run",
            ),
            (
                encoded(&[], Some(1)),
                0,
                "pageDictionaryIndicesInvalid",
                "dictionary-index-prefix",
            ),
            (
                encoded(&[1, 4, 1], None),
                2,
                "pageDictionaryIndicesUnavailable",
                "dictionary Page",
            ),
            (
                DictionaryIndexSource::Unlocated("not a section".to_string()),
                2,
                "pageDictionaryIndicesUnavailable",
                "not a section",
            ),
        ] {
            let (indices, kept) = page_dictionary_indices(&source, present);
            let PageDictionaryIndices::Unavailable {
                code: stated,
                message,
            } = indices
            else {
                panic!("{reason}: the index stream is refused");
            };
            assert_eq!(stated, code);
            assert!(message.contains(reason), "{message}");
            assert!(kept.is_empty());
        }
    }

    #[test]
    fn a_dictionary_index_stream_keeps_only_the_indices_retained_entries_need() {
        // Width 0, one RLE run of 300 zeros: varint 600 is 0xd8 0x04.
        let (indices, kept) = page_dictionary_indices(&encoded(&[0, 0xd8, 0x04], Some(1)), 300);
        assert!(matches!(
            indices,
            PageDictionaryIndices::Decoded { bit_width: 0 }
        ));
        assert_eq!(kept.len(), MAX_PAGE_DETAIL_ENTRIES);
        // The whole stream is checked even past the kept indices.
        let (indices, _) = page_dictionary_indices(&encoded(&[0, 0xd8, 0x04], Some(1)), 301);
        assert!(matches!(indices, PageDictionaryIndices::Unavailable { .. }));
    }
}
