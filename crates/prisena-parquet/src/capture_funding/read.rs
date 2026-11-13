//! Inline counting and an immutable Page cache for funded capture only.
//! Each read uses exactly the source's existing future. Counting is part of
//! the caller's inline async state and adds no independently boxed future.
use crate::ParquetRandomAccess;
use crate::inspection::{RANDOM_ACCESS_PAGE_SCAN_BLOCK_BYTES, decode_page_header_prefix};
use bytes::Bytes;
use polars_parquet_format::PageHeader;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) struct CaptureReader<'a, R: ?Sized> {
    reader: &'a R,
    source_bytes: AtomicU64,
}
impl<'a, R: ParquetRandomAccess + ?Sized> CaptureReader<'a, R> {
    pub(super) fn new(reader: &'a R) -> Self {
        Self {
            reader,
            source_bytes: AtomicU64::new(0),
        }
    }
    pub(super) fn len(&self) -> u64 {
        self.reader.len()
    }
    pub(super) fn source_bytes(&self) -> Result<u64, &'static str> {
        Ok(self.source_bytes.load(Ordering::Acquire))
    }
    pub(super) async fn read_range(&self, range: Range<u64>) -> Result<Bytes, &'static str> {
        let bytes = self
            .reader
            .read_range(range)
            .await
            .map_err(|_| "source-read")?;
        let length = u64::try_from(bytes.len()).map_err(|_| "source-length")?;
        self.source_bytes
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                count.checked_add(length)
            })
            .map_err(|_| "source-counter")?;
        Ok(bytes)
    }
}

pub(super) struct PageHeaderBlocks<'a, 'r, R: ?Sized> {
    reader: &'a CaptureReader<'r, R>,
    source_end: u64,
    buffered_start: Option<u64>,
    // Move the exact original paid range owner into the cache. Replacement
    // holds old+new original owners until assignment drops the old one; the
    // caller's two SDK range slots cover those actual owners, never a copy.
    buffered: Bytes,
}
impl<'a, 'r, R: ParquetRandomAccess + ?Sized> PageHeaderBlocks<'a, 'r, R> {
    pub(super) fn new(reader: &'a CaptureReader<'r, R>, source_end: u64) -> Self {
        Self {
            reader,
            source_end,
            buffered_start: None,
            buffered: Bytes::new(),
        }
    }
    pub(super) async fn read_header(
        &mut self,
        offset: u64,
        chunk_end: u64,
        max_header: u64,
    ) -> Result<(u64, PageHeader), &'static str> {
        // This candidate has no continuation/copy allocation. The complete
        // admitted header prefix fits in a single original range block.
        if max_header == 0 || max_header > RANDOM_ACCESS_PAGE_SCAN_BLOCK_BYTES {
            return Err("page-header-policy");
        }
        let available = chunk_end
            .checked_sub(offset)
            .filter(|_| chunk_end <= self.source_end)
            .ok_or("page-offset")?;
        let limit = available.min(max_header);
        if limit == 0 {
            return Err("page-header-empty");
        }
        if let Some(start) = self.buffered_start {
            let end = start
                .checked_add(self.buffered.len() as u64)
                .ok_or("page-cache-range")?;
            if (start..end).contains(&offset) {
                let local = usize::try_from(offset - start).map_err(|_| "page-cache-offset")?;
                let cached = end - offset;
                let count = usize::try_from(cached.min(limit)).map_err(|_| "page-cache-length")?;
                if let Some(header) = decode_page_header_prefix(
                    &self.buffered[local..local + count],
                    offset,
                    max_header,
                )
                .map_err(|_| "page-header-decode")?
                {
                    return Ok(header);
                }
                if cached >= limit || end == self.source_end {
                    return Err("page-header-limit");
                }
            }
        }
        let count = (self.source_end - offset).min(RANDOM_ACCESS_PAGE_SCAN_BLOCK_BYTES);
        let end = offset.checked_add(count).ok_or("page-read-range")?;
        let first = self.reader.read_range(offset..end).await?;
        if u64::try_from(first.len()).map_err(|_| "page-read-length")? != count {
            return Err("page-short-range");
        }
        let prefix = usize::try_from(limit).map_err(|_| "page-header-length")?;
        let decoded = decode_page_header_prefix(&first[..prefix], offset, max_header)
            .map_err(|_| "page-header-decode");
        self.buffered_start = Some(offset);
        self.buffered = first;
        decoded?.ok_or("page-header-limit")
    }
}
