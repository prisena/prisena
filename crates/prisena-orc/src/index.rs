//! Bounded, source-neutral RowIndex and Bloom stream evidence.
//! The caller owns descriptor identity, revision fences and blocking execution.

use std::io::{Read, Seek, SeekFrom};
use std::mem::size_of;

pub use orc_rust::proto;
pub use orc_rust::proto::CompressionKind;
use prost::Message;

use crate::{compression, wire};
#[cfg(any(test, feature = "test-support"))]
#[path = "index_fixtures.rs"]
pub mod fixtures;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexKind {
    RowIndex,
    BloomFilter,
    BloomFilterUtf8,
}

#[derive(Clone, Debug)]
pub struct IndexStreamRequest {
    /// Absolute source extent from a captured, revision-bound stream directory.
    pub offset: u64,
    pub stored_length: u64,
    pub kind: IndexKind,
    pub compression: CompressionKind,
    pub block_size: u64,
}

/// All limits apply to this single stream, including all entries combined.
#[derive(Clone, Debug)]
pub struct IndexReadBudget {
    pub max_stored_bytes: u64,
    pub max_decoded_bytes: u64,
    pub max_protobuf_bytes: u64,
    pub max_retained_bytes: u64,
    pub max_entries: usize,
    pub max_positions_per_entry: usize,
    pub max_positions: usize,
    pub max_bitmap_bytes: usize,
    pub max_string_bytes: usize,
    pub max_bucket_values: usize,
}

impl Default for IndexReadBudget {
    fn default() -> Self {
        Self {
            max_stored_bytes: 8 * 1024 * 1024,
            max_decoded_bytes: 8 * 1024 * 1024,
            max_protobuf_bytes: 16 * 1024 * 1024,
            max_retained_bytes: 16 * 1024 * 1024,
            max_entries: 4096,
            max_positions_per_entry: 1024,
            max_positions: 262_144,
            max_bitmap_bytes: 4 * 1024 * 1024,
            max_string_bytes: 16 * 1024,
            max_bucket_values: 64,
        }
    }
}

impl IndexReadBudget {
    pub fn validate(&self) -> Result<(), String> {
        if self.max_stored_bytes > 64 * 1024 * 1024
            || self.max_decoded_bytes > 64 * 1024 * 1024
            || self.max_protobuf_bytes > 128 * 1024 * 1024
            || self.max_retained_bytes > 128 * 1024 * 1024
            || self.max_entries > 65_536
            || self.max_positions_per_entry > 4096
            || self.max_positions > 4_194_304
            || self.max_bitmap_bytes > 64 * 1024 * 1024
            || self.max_string_bytes > 1024 * 1024
            || self.max_bucket_values > 4096
        {
            return Err("ORC index limits exceed the parser's fixed hard ceilings".into());
        }
        Ok(())
    }

    /// Conservative simultaneous component allowance, excluding caller-owned
    /// source state and allocator bookkeeping; not a process RSS measurement.
    pub fn working_bytes_upper_bound(&self) -> Result<u64, String> {
        self.validate()?;
        self.max_stored_bytes
            .checked_add(
                self.max_decoded_bytes
                    .checked_mul(2)
                    .ok_or("ORC index working allowance overflows")?,
            )
            .and_then(|v| v.checked_add(self.max_protobuf_bytes))
            .and_then(|v| v.checked_add(self.max_retained_bytes))
            .and_then(|v| v.checked_add(16 * 1024 * 1024))
            .ok_or_else(|| "ORC index working allowance overflows".into())
    }
}

#[derive(Clone, Debug)]
pub struct BloomSummary {
    pub ordinal: u32,
    pub num_hash_functions: Option<u32>,
    pub word_bit_count: u64,
    pub word_set_bits: u64,
    pub utf8_bit_count: Option<u64>,
    pub utf8_set_bits: Option<u64>,
}

#[derive(Clone, Debug)]
pub enum IndexPayload {
    /// Entry ordinals and positions are raw evidence. A position can include
    /// codec and RLE state; it is not an absolute source offset or a row ID.
    RowIndex(proto::RowIndex),
    /// Preserve both optional encodings independently, including missing hash
    /// count and empty filters. This performs no membership or validity query.
    BloomFilter {
        index: proto::BloomFilterIndex,
        summaries: Vec<BloomSummary>,
    },
}

#[derive(Clone, Debug)]
pub struct IndexDetail {
    pub request: IndexStreamRequest,
    pub source_bytes: u64,
    pub decoded_bytes: u64,
    /// Conservative preflight materialization admission, not a measured heap.
    pub protobuf_bytes: u64,
    pub payload: IndexPayload,
}

fn statistics_heap(stats: &proto::ColumnStatistics) -> u64 {
    let mut bytes = 0;
    if let Some(value) = &stats.string_statistics {
        bytes += [
            &value.minimum,
            &value.maximum,
            &value.lower_bound,
            &value.upper_bound,
        ]
        .into_iter()
        .flatten()
        .map(|s| s.capacity() as u64)
        .sum::<u64>();
    }
    if let Some(value) = &stats.decimal_statistics {
        bytes += [&value.minimum, &value.maximum, &value.sum]
            .into_iter()
            .flatten()
            .map(|s| s.capacity() as u64)
            .sum::<u64>();
    }
    if let Some(value) = &stats.bucket_statistics {
        bytes += (value.count.capacity() * size_of::<u64>()) as u64;
    }
    bytes
}

impl IndexDetail {
    pub fn retained_bytes(&self) -> u64 {
        let mut bytes = size_of::<Self>() as u64;
        match &self.payload {
            IndexPayload::RowIndex(index) => {
                bytes += (index.entry.capacity() * size_of::<proto::RowIndexEntry>()) as u64;
                for entry in &index.entry {
                    bytes += (entry.positions.capacity() * size_of::<u64>()) as u64;
                    if let Some(stats) = &entry.statistics {
                        bytes += statistics_heap(stats);
                    }
                }
            }
            IndexPayload::BloomFilter { index, summaries } => {
                bytes += (index.bloom_filter.capacity() * size_of::<proto::BloomFilter>()) as u64
                    + (summaries.capacity() * size_of::<BloomSummary>()) as u64;
                for filter in &index.bloom_filter {
                    bytes += (filter.bitset.capacity() * size_of::<u64>()) as u64
                        + filter
                            .utf8bitset
                            .as_ref()
                            .map_or(0, |v| v.capacity() as u64);
                }
            }
        }
        bytes
    }
}

pub fn inspect_index_stream<R: Read + Seek>(
    reader: &mut R,
    file_size: u64,
    request: &IndexStreamRequest,
    budget: &IndexReadBudget,
    checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<IndexDetail, String> {
    budget.validate()?;
    checkpoint()?;
    if request.compression == CompressionKind::Lzo {
        return Err("ORC LZO index streams are not supported".into());
    }
    if request.compression != CompressionKind::None
        && (request.block_size == 0 || request.block_size > 8 * 1024 * 1024)
    {
        return Err("ORC index compression block size is outside its fixed ceiling".into());
    }
    let end = request
        .offset
        .checked_add(request.stored_length)
        .ok_or("ORC index source extent overflows")?;
    if end > file_size {
        return Err("ORC index source extent is outside the source".into());
    }
    if request.stored_length > budget.max_stored_bytes {
        return Err("ORC index exceeds its stored/source byte budget".into());
    }
    let length = usize::try_from(request.stored_length)
        .map_err(|_| "ORC index source extent does not fit this platform")?;
    let mut stored = allocate(length)?;
    reader
        .seek(SeekFrom::Start(request.offset))
        .map_err(|e| format!("Cannot seek ORC index source: {e}"))?;
    let mut source_bytes = 0;
    while source_bytes < request.stored_length {
        checkpoint()?;
        let start = source_bytes as usize;
        let end = stored.len().min(start + 64 * 1024);
        let count = reader
            .read(&mut stored[start..end])
            .map_err(|e| format!("Cannot read ORC index source: {e}"))?;
        if count == 0 {
            return Err("ORC source ended inside the index stream".into());
        }
        if count > end - start {
            return Err("ORC source returned an invalid read count".into());
        }
        source_bytes += count as u64;
    }
    checkpoint()?;
    let decoded = compression::decode(
        &stored,
        request.compression,
        request.block_size,
        budget.max_decoded_bytes,
        checkpoint,
    )?;
    drop(stored);
    let protobuf_bytes = wire::validate_index(&decoded, request.kind, budget, checkpoint)?;
    // The preflight entry bound also admits the one fixed-size Bloom summary
    // per entry. Final retained accounting includes their actual capacity.
    let payload = match request.kind {
        IndexKind::RowIndex => IndexPayload::RowIndex(
            proto::RowIndex::decode(decoded.as_slice())
                .map_err(|e| format!("Invalid ORC RowIndex protobuf: {e}"))?,
        ),
        IndexKind::BloomFilter | IndexKind::BloomFilterUtf8 => {
            let index = proto::BloomFilterIndex::decode(decoded.as_slice())
                .map_err(|e| format!("Invalid ORC BloomFilterIndex protobuf: {e}"))?;
            let mut summaries = Vec::new();
            summaries
                .try_reserve_exact(index.bloom_filter.len())
                .map_err(|_| "Cannot reserve bounded ORC Bloom summaries")?;
            for (ordinal, filter) in index.bloom_filter.iter().enumerate() {
                checkpoint()?;
                let mut word_set_bits = 0;
                for chunk in filter.bitset.chunks(2048) {
                    checkpoint()?;
                    word_set_bits += chunk.iter().map(|v| u64::from(v.count_ones())).sum::<u64>();
                }
                let utf8_set_bits = if let Some(bitmap) = &filter.utf8bitset {
                    let mut count = 0;
                    for chunk in bitmap.chunks(16 * 1024) {
                        checkpoint()?;
                        count += chunk.iter().map(|v| u64::from(v.count_ones())).sum::<u64>();
                    }
                    Some(count)
                } else {
                    None
                };
                summaries.push(BloomSummary {
                    ordinal: u32::try_from(ordinal)
                        .map_err(|_| "ORC Bloom entry ordinal overflows")?,
                    num_hash_functions: filter.num_hash_functions,
                    word_bit_count: (filter.bitset.len() as u64) * 64,
                    word_set_bits,
                    utf8_bit_count: filter.utf8bitset.as_ref().map(|v| (v.len() as u64) * 8),
                    utf8_set_bits,
                });
            }
            IndexPayload::BloomFilter { index, summaries }
        }
    };
    let detail = IndexDetail {
        request: request.clone(),
        source_bytes,
        decoded_bytes: decoded.len() as u64,
        protobuf_bytes,
        payload,
    };
    if detail.retained_bytes() > budget.max_retained_bytes {
        return Err("ORC index exceeds its retained capacity budget".into());
    }
    checkpoint()?;
    Ok(detail)
}

fn allocate(length: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|_| "Cannot reserve bounded ORC index storage")?;
    bytes.resize(length, 0);
    Ok(bytes)
}

#[cfg(test)]
#[path = "index_tests.rs"]
mod tests;
