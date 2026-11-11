//! Prior-funded Page arena capture over the same bounded range/header reader.
//! No data payload decode, Reader final receipt or source admission occurs here.
use super::read::{CaptureReader, PageHeaderBlocks};
use super::{
    CaptureAllocations, CaptureFundingError, ParquetCaptureFunding, Result, VectorAllocation,
};
use crate::inspection::{
    MAX_PAGE_WARNINGS, ParquetPageInventory, RANDOM_ACCESS_PAGE_SCAN_BLOCK_BYTES, encoding_name,
    page_kind,
};
use crate::{ParquetOpenBudget, ParquetPage, ParquetPageKind, ParquetRandomAccess, RowRangeSource};
use datafusion::parquet::file::metadata::ColumnChunkMetaData;
use std::alloc::Layout;
use std::fmt::{self, Write};
use std::ops::Range;

pub(super) const COALESCED_PAGE_SCAN_BYTES: u64 = 16 * 1024;

fn chunk_extent(
    chunk: &ColumnChunkMetaData,
    data_end: u64,
) -> std::result::Result<Range<u64>, &'static str> {
    if chunk.file_path().is_some() {
        return Err("external-column-file");
    }
    let start = u64::try_from(
        chunk
            .dictionary_page_offset()
            .unwrap_or_else(|| chunk.data_page_offset()),
    )
    .map_err(|_| "page-offset")?;
    let bytes = u64::try_from(chunk.compressed_size()).map_err(|_| "chunk-size")?;
    let end = start
        .checked_add(bytes)
        .filter(|end| *end <= data_end && (bytes == 0 || start >= 4))
        .ok_or("chunk-extent")?;
    Ok(start..end)
}

pub(super) async fn capture_pages<R: ParquetRandomAccess + ?Sized, C: ParquetCaptureFunding>(
    metadata: &datafusion::parquet::file::metadata::ParquetMetaData,
    data_end: u64,
    reader: &CaptureReader<'_, R>,
    policy: &ParquetOpenBudget,
    funding: &C,
    journal: &mut CaptureAllocations<'_, C>,
) -> Result<Vec<Vec<ParquetPageInventory>>, C> {
    if policy.page_header_bytes == 0
        || policy.page_header_bytes > ParquetOpenBudget::default().page_header_bytes
        || policy.page_header_bytes > RANDOM_ACCESS_PAGE_SCAN_BLOCK_BYTES
    {
        return Err(CaptureFundingError::Invalid("page-header-policy"));
    }
    let mut inventories = journal.vec(metadata.num_row_groups())?;
    let mut total = 0usize;
    let limit = usize::try_from(policy.pages).map_err(|_| CaptureFundingError::Layout)?;
    for (row, group) in metadata.row_groups().iter().enumerate() {
        let mut columns = journal.vec(group.num_columns())?;
        let mut first_column = 0;
        while first_column < group.num_columns() {
            let first = chunk_extent(group.column(first_column), data_end)
                .map_err(CaptureFundingError::Invalid)?;
            let mut read_ahead_end = first.end;
            let mut next_column = first_column + 1;
            // A larger or empty chunk keeps its single-chunk behavior. Only
            // contiguous validated extents in this row group can share a read.
            if !first.is_empty() && first.end - first.start <= COALESCED_PAGE_SCAN_BYTES {
                for chunk in &group.columns()[next_column..] {
                    funding.check_live().map_err(CaptureFundingError::Owner)?;
                    let Ok(extent) = chunk_extent(chunk, data_end) else {
                        break;
                    };
                    if extent.is_empty()
                        || extent.start != read_ahead_end
                        || extent.end - first.start > COALESCED_PAGE_SCAN_BYTES
                    {
                        break;
                    }
                    read_ahead_end = extent.end;
                    next_column += 1;
                }
            }
            let mut headers = PageHeaderBlocks::new(reader, read_ahead_end);
            for column in first_column..next_column {
                let extent = chunk_extent(group.column(column), data_end)
                    .map_err(CaptureFundingError::Invalid)?;
                let pages = chunk_pages(
                    metadata,
                    &mut headers,
                    extent,
                    ChunkCapture {
                        row,
                        column,
                        max_header: policy.page_header_bytes,
                        max_pages: limit.saturating_sub(total),
                    },
                    funding,
                    journal,
                )
                .await?;
                total = total
                    .checked_add(pages.page_count())
                    .ok_or(CaptureFundingError::Layout)?;
                columns.push(pages);
            }
            first_column = next_column;
        }
        inventories.push(columns);
    }
    Ok(inventories)
}
struct ChunkCapture {
    row: usize,
    column: usize,
    max_header: u64,
    max_pages: usize,
}

async fn chunk_pages<R: ParquetRandomAccess + ?Sized, C: ParquetCaptureFunding>(
    metadata: &datafusion::parquet::file::metadata::ParquetMetaData,
    headers: &mut PageHeaderBlocks<'_, '_, R>,
    extent: Range<u64>,
    scope: ChunkCapture,
    funding: &C,
    journal: &mut CaptureAllocations<'_, C>,
) -> Result<ParquetPageInventory, C> {
    let ChunkCapture {
        row,
        column,
        max_header,
        max_pages,
    } = scope;
    let group = metadata
        .row_groups()
        .get(row)
        .ok_or(CaptureFundingError::Invalid("row-group"))?;
    let chunk = group
        .columns()
        .get(column)
        .ok_or(CaptureFundingError::Invalid("column"))?;
    let Range { start, end } = extent;
    let row_count =
        u64::try_from(group.num_rows()).map_err(|_| CaptureFundingError::Invalid("row-count"))?;
    // The SAME published bounded header parser's source/allocation formula.
    // Exact range bodies are privately quarantined/paid by the Reader backend.
    // The funded cache moves those immutable Bytes owners without copying.
    // Its one-block prefix covers the complete admitted64KiB header limit.
    let header_bytes = prisena_parquet_admission::page_header_allocation_bytes(max_header)
        .map_err(|_| CaptureFundingError::Layout)?;
    let header_layout = Layout::from_size_align(header_bytes, std::mem::align_of::<usize>())
        .map_err(|_| CaptureFundingError::Layout)?;
    let _header_working = funding
        .reserve_working(header_layout)
        .map_err(CaptureFundingError::Owner)?;
    let mut warnings = Warnings::default();
    let declared = chunk.offset_index_offset().is_some();
    let locations = if declared {
        metadata
            .offset_index()
            .and_then(|g| g.get(row))
            .and_then(|c| c.get(column))
            .map(|v| v.page_locations().as_slice())
    } else {
        None
    };
    if declared && locations.is_none() {
        warnings.push(format_args!("The footer declares an Offset Index, but it was not retained in this Session; Page row ranges fall back to page-header evidence where possible."), journal)?;
    }
    let mut pages = Vec::new();
    let mut page_allocation = VectorAllocation::default();
    let mut position = start;
    let mut data_ordinal = 0usize;
    let mut derived_first = Some(0u64);
    let flat = chunk.column_descr().max_rep_level() == 0;
    while position < end {
        funding.check_live().map_err(CaptureFundingError::Owner)?;
        if pages.len() >= max_pages {
            return Err(CaptureFundingError::Invalid("page-count-limit"));
        }
        let (header_size, header) = headers
            .read_header(position, end, max_header)
            .await
            .map_err(|_| CaptureFundingError::SourceRead)?;
        let compressed = u64::try_from(header.compressed_page_size)
            .map_err(|_| CaptureFundingError::Invalid("page-compressed-size"))?;
        let uncompressed = u64::try_from(header.uncompressed_page_size)
            .map_err(|_| CaptureFundingError::Invalid("page-uncompressed-size"))?;
        let next = position
            .checked_add(header_size)
            .and_then(|n| n.checked_add(compressed))
            .filter(|next| *next > position && *next <= end)
            .ok_or(CaptureFundingError::Invalid("page-extent"))?;
        let kind = page_kind(&header);
        let data = matches!(
            kind,
            ParquetPageKind::DataPageV1 | ParquetPageKind::DataPageV2
        );
        let ordinal = data.then_some(data_ordinal);
        let (encoding, num_values, num_rows, num_nulls) = match kind {
            ParquetPageKind::Dictionary => header.dictionary_page_header.as_ref().map(|h| {
                (
                    Some(h.encoding.0),
                    u64::try_from(h.num_values).ok(),
                    None,
                    None,
                )
            }),
            ParquetPageKind::DataPageV1 => header.data_page_header.as_ref().map(|h| {
                (
                    Some(h.encoding.0),
                    u64::try_from(h.num_values).ok(),
                    None,
                    None,
                )
            }),
            ParquetPageKind::DataPageV2 => header.data_page_header_v2.as_ref().map(|h| {
                (
                    Some(h.encoding.0),
                    u64::try_from(h.num_values).ok(),
                    u64::try_from(h.num_rows).ok(),
                    u64::try_from(h.num_nulls).ok(),
                )
            }),
            _ => None,
        }
        .unwrap_or((None, None, None, None));
        let encoding = match encoding {
            Some(value) => Some(journal.string(encoding_name(value))?),
            None => None,
        };
        let mut first_row = None;
        let mut count = None;
        let mut source = RowRangeSource::Unknown;
        if data {
            if let Some(location) = locations.and_then(|v| v.get(data_ordinal)) {
                if u64::try_from(location.offset).ok() == Some(position) {
                    let first = u64::try_from(location.first_row_index)
                        .map_err(|_| CaptureFundingError::Invalid("offset-index-first-row"))?;
                    let last = locations
                        .and_then(|v| v.get(data_ordinal + 1))
                        .map(|v| u64::try_from(v.first_row_index))
                        .transpose()
                        .map_err(|_| CaptureFundingError::Invalid("offset-index-next-row"))?
                        .unwrap_or(row_count);
                    if last < first || last > row_count {
                        return Err(CaptureFundingError::Invalid("offset-index-row-range"));
                    }
                    first_row = Some(first);
                    count = Some(last - first);
                    source = RowRangeSource::OffsetIndex;
                } else {
                    warnings.push(format_args!("Offset Index location for data page {data_ordinal} does not match its scanned Page offset."), journal)?;
                }
            }
            if first_row.is_none() {
                let from_header = match kind {
                    ParquetPageKind::DataPageV2 => num_rows,
                    ParquetPageKind::DataPageV1 if flat => num_values,
                    _ => None,
                };
                if let (Some(first), Some(rows)) = (derived_first, from_header)
                    && first.saturating_add(rows) <= row_count
                {
                    first_row = Some(first);
                    count = Some(rows);
                    source = if matches!(kind, ParquetPageKind::DataPageV2) {
                        RowRangeSource::PageHeader
                    } else {
                        RowRangeSource::FlatValueCount
                    };
                }
            }
            derived_first = match (first_row, count) {
                (Some(first), Some(rows)) => first.checked_add(rows),
                _ => None,
            };
            data_ordinal += 1;
        }
        let available = data && first_row.is_some() && count.is_some();
        let reason = if available {
            None
        } else {
            Some(journal.string(if !data { match kind {
            ParquetPageKind::Dictionary => "Dictionary Pages encode a lookup table, not a logical row window.",
            ParquetPageKind::Index => "Index Pages are physical index evidence, not logical row data.",
            _ => "This Page kind is not a supported logical data preview.",
        } } else { "This Data Page has no trustworthy row range. Nested/repeated Data Page V1 values cannot be mapped to rows without a loaded Offset Index." })?)
        };
        let page = ParquetPage {
            row_group: row,
            column,
            ordinal: pages.len(),
            data_page_ordinal: ordinal,
            kind,
            encoding,
            offset: position,
            header_bytes: header_size,
            compressed_bytes: compressed,
            uncompressed_bytes: uncompressed,
            num_values,
            num_rows,
            num_nulls,
            first_row_index: first_row,
            row_count: count,
            row_range_source: source,
            preview_available: available,
            preview_unavailable_reason: reason,
        };
        journal.push(&mut pages, &mut page_allocation, page)?;
        position = next;
    }
    if let Some(locations) = locations
        && locations.len() != data_ordinal
    {
        warnings.push(format_args!("Offset Index describes {} data pages, while the Column Chunk scan found {data_ordinal}.", locations.len()), journal)?;
    }
    Ok(ParquetPageInventory::captured(
        pages,
        warnings.finish(journal)?,
    ))
}

const WARNING_LIMIT: usize = MAX_PAGE_WARNINGS;
#[derive(Default)]
struct Warnings {
    values: Vec<String>,
    allocation: VectorAllocation,
    omitted: usize,
}
impl Warnings {
    fn push<C: ParquetCaptureFunding>(
        &mut self,
        args: fmt::Arguments<'_>,
        journal: &mut CaptureAllocations<'_, C>,
    ) -> Result<(), C> {
        if self.values.iter().any(|value| matches_text(args, value)) {
            return Ok(());
        }
        if self.values.len() >= WARNING_LIMIT - 1 {
            self.omitted = self.omitted.saturating_add(1);
            return Ok(());
        }
        let value = journal.formatted(args)?;
        journal.push(&mut self.values, &mut self.allocation, value)
    }
    fn finish<C: ParquetCaptureFunding>(
        mut self,
        journal: &mut CaptureAllocations<'_, C>,
    ) -> Result<Vec<String>, C> {
        self.values.sort_unstable();
        if self.omitted > 0 {
            let summary = journal.formatted(format_args!("{} additional Page warning observations were omitted by the {WARNING_LIMIT}-warning response limit.", self.omitted))?;
            journal.push(&mut self.values, &mut self.allocation, summary)?;
        }
        Ok(self.values)
    }
}
struct MatchText<'a>(&'a str);
impl Write for MatchText<'_> {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        self.0 = self.0.strip_prefix(value).ok_or(fmt::Error)?;
        Ok(())
    }
}
fn matches_text(arguments: fmt::Arguments<'_>, value: &str) -> bool {
    let mut writer = MatchText(value);
    fmt::write(&mut writer, arguments).is_ok() && writer.0.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn warning_comparison_has_exact_no_allocation_text_semantics() {
        assert!(matches_text(format_args!("item{}", 17), "item17"));
        assert!(!matches_text(format_args!("item{}", 17), "item170"));
        assert!(!matches_text(format_args!("item{}", 170), "item17"));
        assert!(matches_text(format_args!("中文{}", 2), "中文2"));
    }
}
