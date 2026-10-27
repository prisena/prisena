//! Complete selected-column Page scan before any Arrow reader is constructed.
use std::io::Cursor;
use std::mem::size_of;

use bytes::Bytes;
use parquet::basic::{CompressionCodec, Encoding, Type};
use parquet::column::page::Page;
use parquet::file::metadata::ColumnChunkMetaData;
use polars_parquet_format::{PageHeader, PageType};

use super::payload::{self, Scalar, Work};
use super::scalar::ScalarLayout;
use super::{PhysicalControl, PhysicalError, PhysicalLimits};

type Result<T, C> = std::result::Result<T, PhysicalError<<C as PhysicalControl>::Error>>;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Level {
    pub rep: i16,
    pub def: i16,
}
pub(super) struct CheckedPage {
    pub page: Page,
    pub num_rows: u32,
}
pub(super) struct CheckedColumn {
    pub pages: Vec<CheckedPage>,
    pub levels: Vec<Level>,
    pub num_rows: u64,
    pub num_values: u64,
    pub expanded_binary_bytes: u64,
    /// Decoded payload plus every consumed Page header, including dictionaries.
    pub decoded_bytes: u64,
    pub dictionary_bytes: u64,
    pub dictionary_values: u64,
    pub owned_bytes: u64,
    pub work_steps: usize,
}
struct Dictionary {
    entries: usize,
    lengths: Vec<usize>,
}
fn invalid<E>(reason: &'static str) -> PhysicalError<E> {
    PhysicalError::Invalid(reason)
}
fn usize_value<E>(n: i64, reason: &'static str) -> std::result::Result<usize, PhysicalError<E>> {
    usize::try_from(n).map_err(|_| invalid(reason))
}
fn page_value<E>(n: i32, reason: &'static str) -> std::result::Result<usize, PhysicalError<E>> {
    usize::try_from(n).map_err(|_| invalid(reason))
}
fn encoding<E>(n: i32) -> std::result::Result<Encoding, PhysicalError<E>> {
    match n {
        0 => Ok(Encoding::PLAIN),
        2 => Ok(Encoding::PLAIN_DICTIONARY),
        3 => Ok(Encoding::RLE),
        8 => Ok(Encoding::RLE_DICTIONARY),
        _ => Err(PhysicalError::Unsupported("value-encoding")),
    }
}
fn add<E>(
    a: usize,
    b: usize,
    reason: &'static str,
) -> std::result::Result<usize, PhysicalError<E>> {
    a.checked_add(b).ok_or(invalid(reason))
}

/// An admitted complete column interval. Absolute file positions stay u64;
/// only the bounded buffer and its local Page cursors use usize.
pub(super) struct ColumnScan {
    physical: Type,
    values: usize,
    data_offset: u64,
    dictionary_offset: Option<u64>,
    pub(super) start: u64,
    pub(super) end: u64,
    stored_size: usize,
    declared_decoded: usize,
}
impl ColumnScan {
    #[cfg(test)]
    pub(super) fn new<C: PhysicalControl>(
        chunk: &ColumnChunkMetaData,
        limits: &PhysicalLimits,
        control: &mut C,
    ) -> Result<Self, C> {
        Self::new_with_options(chunk, limits, super::PhysicalOptions::default(), control)
    }
    pub(super) fn new_with_options<C: PhysicalControl>(
        chunk: &ColumnChunkMetaData,
        limits: &PhysicalLimits,
        options: super::PhysicalOptions,
        control: &mut C,
    ) -> Result<Self, C> {
        Self::new_profile(chunk, limits, options, control, false)
    }
    #[cfg(test)]
    pub(super) fn new_flat_owned<C: PhysicalControl>(
        chunk: &ColumnChunkMetaData,
        limits: &PhysicalLimits,
        control: &mut C,
    ) -> Result<Self, C> {
        Self::new_flat_owned_with_options(chunk, limits, super::PhysicalOptions::default(), control)
    }
    pub(super) fn new_flat_owned_with_options<C: PhysicalControl>(
        chunk: &ColumnChunkMetaData,
        limits: &PhysicalLimits,
        options: super::PhysicalOptions,
        control: &mut C,
    ) -> Result<Self, C> {
        Self::new_profile(chunk, limits, options, control, true)
    }
    fn new_profile<C: PhysicalControl>(
        chunk: &ColumnChunkMetaData,
        limits: &PhysicalLimits,
        options: super::PhysicalOptions,
        control: &mut C,
        flat_owned: bool,
    ) -> Result<Self, C> {
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        let physical = chunk.column_descr().physical_type();
        if options.admits_hudi_v6() {
            super::levels::scalar::<C::Error>(
                chunk.column_descr().self_type(),
                options,
                flat_owned,
                super::scalar::ScalarPolicy::Original,
            )?;
        } else if super::levels::decimal_i64(chunk.column_descr().self_type())
            || !matches!(
                physical,
                Type::BOOLEAN | Type::INT32 | Type::INT64 | Type::BYTE_ARRAY
            ) && !(flat_owned && physical == Type::DOUBLE)
        {
            return Err(PhysicalError::Unsupported("physical-scalar"));
        }
        if !matches!(
            chunk.compression_codec(),
            CompressionCodec::UNCOMPRESSED | CompressionCodec::SNAPPY
        ) && !(options.admits_gzip() && chunk.compression_codec() == CompressionCodec::GZIP)
        {
            return Err(PhysicalError::Unsupported("compression"));
        }
        let values = usize_value(chunk.num_values(), "column-values")?;
        if values > limits.max_column_values {
            return Err(PhysicalError::Limit("column-values"));
        }
        let data_offset =
            u64::try_from(chunk.data_page_offset()).map_err(|_| invalid("data-offset"))?;
        let dictionary_offset = chunk
            .dictionary_page_offset()
            .map(|n| u64::try_from(n).map_err(|_| invalid("dictionary-offset")))
            .transpose()?;
        if dictionary_offset.is_some_and(|offset| offset >= data_offset) {
            return Err(invalid("dictionary-offset"));
        }
        let start = dictionary_offset.unwrap_or(data_offset);
        let stored_size = usize_value(chunk.compressed_size(), "column-stored-size")?;
        let declared_decoded = usize_value(chunk.uncompressed_size(), "column-decoded-size")?;
        let end = absolute_offset(start, stored_size, "column-extent")?;
        Ok(Self {
            physical,
            values,
            data_offset,
            dictionary_offset,
            start,
            end,
            stored_size,
            declared_decoded,
        })
    }
}
fn absolute_offset<E>(
    start: u64,
    local: usize,
    reason: &'static str,
) -> std::result::Result<u64, PhysicalError<E>> {
    start.checked_add(local as u64).ok_or(invalid(reason))
}

/// The caller holds the joint scan permit before calling. Retained decoded
/// bodies never exceed the metadata's admitted uncompressed total (which also
/// includes headers). Extra scratch is one capped Page, header allocation policy,
/// temporary dictionary lengths and at most two Page-vector allocations.
#[cfg(test)]
pub(super) fn scan_column<C: PhysicalControl>(
    source: &[u8],
    chunk: &ColumnChunkMetaData,
    layout: impl Into<ScalarLayout>,
    limits: &PhysicalLimits,
    control: &mut C,
) -> Result<CheckedColumn, C> {
    scan_column_with_options(
        source,
        chunk,
        layout,
        limits,
        super::PhysicalOptions::default(),
        control,
    )
}
pub(super) fn scan_column_with_options<C: PhysicalControl>(
    source: &[u8],
    chunk: &ColumnChunkMetaData,
    layout: impl Into<ScalarLayout>,
    limits: &PhysicalLimits,
    options: super::PhysicalOptions,
    control: &mut C,
) -> Result<CheckedColumn, C> {
    let scan = ColumnScan::new_with_options(chunk, limits, options, control)?;
    let start = usize::try_from(scan.start).map_err(|_| invalid("column-extent"))?;
    let end = usize::try_from(scan.end).map_err(|_| invalid("column-extent"))?;
    let bytes = source.get(start..end).ok_or(invalid("column-extent"))?;
    scan_column_buffer(bytes, scan.start, scan, chunk, layout, limits, control)
}

/// Consume the complete compact column buffer at its real file position. This
/// is the same scanner used by captured sources, with no padding to absolute
/// offsets and no separate parser/decoder or source authority.
pub(super) fn scan_column_buffer<C: PhysicalControl>(
    bytes: &[u8],
    absolute_start: u64,
    scan: ColumnScan,
    chunk: &ColumnChunkMetaData,
    layout: impl Into<ScalarLayout>,
    limits: &PhysicalLimits,
    control: &mut C,
) -> Result<CheckedColumn, C> {
    let layout = layout.into();
    if absolute_start != scan.start || bytes.len() != scan.stored_size {
        return Err(invalid("column-extent"));
    }
    let ColumnScan {
        physical,
        values,
        data_offset,
        dictionary_offset,
        start,
        declared_decoded,
        ..
    } = scan;
    // Same checked chunk used by ColumnScan::new_profile; only the explicit
    // Hudi option can admit its exact Decimal annotation. Keep this local,
    // rather than enlarging the retained ColumnScan/Scalar layouts.
    let decimal_i64 = super::levels::decimal_i64(chunk.column_descr().self_type());
    let max_rep = chunk.column_descr().max_rep_level();
    let max_def = chunk.column_descr().max_def_level();
    if max_rep < 0 || max_def < 0 {
        return Err(invalid("level-maximum"));
    }
    let mut out = CheckedColumn {
        pages: Vec::new(),
        levels: Vec::new(),
        num_rows: 0,
        num_values: 0,
        expanded_binary_bytes: 0,
        decoded_bytes: 0,
        dictionary_bytes: 0,
        dictionary_values: 0,
        owned_bytes: 0,
        work_steps: 0,
    };
    out.levels
        .try_reserve_exact(values)
        .map_err(|_| PhysicalError::Allocation)?;
    let mut dictionary: Option<Dictionary> = None;
    let mut work = Work::new(limits.max_work_steps);
    let mut at = 0usize;
    let mut buffers_owned = 0usize;
    let mut data_seen = false;
    let mut expected_data_offset = data_offset;
    while at < bytes.len() {
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        if out.pages.len() == limits.max_pages {
            return Err(PhysicalError::Limit("pages"));
        }
        let absolute = absolute_offset(start, at, "page-offset")?;
        let input = &bytes[at..bytes
            .len()
            .min(add(at, limits.max_header_bytes, "header-limit")?)];
        let header_bytes =
            crate::footer::preflight_page_header_prefix(input, || control.checkpoint())?;
        if header_bytes == 0 || header_bytes > limits.max_header_bytes {
            return Err(PhysicalError::Limit("header-bytes"));
        }
        // The zero-tree prefix gives the exact header extent before the raw
        // header materializer allocates. Header bytes share the decoded budget.
        let with_header = add(out.decoded_bytes as usize, header_bytes, "decoded-total")?;
        if with_header > limits.max_decoded_bytes {
            return Err(PhysicalError::Limit("decoded-bytes"));
        }
        if with_header > declared_decoded {
            return Err(invalid("column-decoded-total"));
        }
        work.step(header_bytes, control)?;
        let mut cursor = Cursor::new(&input[..header_bytes]);
        let header = crate::decode_page_header(&mut cursor, header_bytes as u64)
            .map_err(|_| invalid("page-header"))?;
        if cursor.position() != header_bytes as u64 {
            return Err(invalid("header-interpretation"));
        }
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        let stored = page_value(header.compressed_page_size, "page-stored-size")?;
        let decoded = page_value(header.uncompressed_page_size, "page-decoded-size")?;
        if stored > limits.max_page_bytes || decoded > limits.max_page_bytes {
            return Err(PhysicalError::Limit("page-bytes"));
        }
        let total_decoded = add(with_header, decoded, "decoded-total")?;
        if total_decoded > limits.max_decoded_bytes {
            return Err(PhysicalError::Limit("decoded-bytes"));
        }
        if total_decoded > declared_decoded {
            return Err(invalid("column-decoded-total"));
        }
        at = add(at, header_bytes, "page-extent")?;
        let body_end = add(at, stored, "page-extent")?;
        let body = bytes.get(at..body_end).ok_or(invalid("page-extent"))?;
        at = body_end;
        check_crc(&header, body, &mut work, control)?;
        let variants = usize::from(header.data_page_header.is_some())
            + usize::from(header.data_page_header_v2.is_some())
            + usize::from(header.dictionary_page_header.is_some())
            + usize::from(header.index_page_header.is_some());
        if variants != 1 {
            return Err(invalid("page-header-variant"));
        }
        let is_dictionary = header.type_ == PageType::DICTIONARY_PAGE;
        if is_dictionary {
            let declared_position = match dictionary_offset {
                Some(offset) => offset == absolute,
                None => absolute == data_offset && out.pages.is_empty(),
            };
            if dictionary.is_some() || data_seen || !declared_position {
                return Err(invalid("dictionary-order"));
            }
            // Historical writers can omit dictionary_page_offset and point
            // data_page_offset at the initial dictionary. Parquet59.3 starts
            // at that offset and consumes the observed dictionary first. Only
            // this first, contiguous, fully checked Page can move the expected
            // first-data position; explicit dictionary/data offsets stay exact.
            if dictionary_offset.is_none() {
                expected_data_offset = absolute_offset(start, at, "data-offset")?;
            }
            let dictionary_header = header
                .dictionary_page_header
                .as_ref()
                .ok_or(invalid("dictionary-header"))?;
            let count = page_value(dictionary_header.num_values, "dictionary-values")?;
            if count > limits.max_dictionary_values {
                return Err(PhysicalError::Limit("dictionary-values"));
            }
            if decoded > limits.max_dictionary_bytes {
                return Err(PhysicalError::Limit("dictionary-bytes"));
            }
            if !matches!(dictionary_header.encoding.0, 0 | 2) || physical == Type::BOOLEAN {
                return Err(PhysicalError::Unsupported("dictionary-encoding"));
            }
            // All count/size policy fences precede decoded or dictionary buffers.
            let buffer = decompress(body, decoded, 0, true, chunk, &mut work, control)?;
            let mut lengths = Vec::new();
            if physical == Type::BYTE_ARRAY {
                lengths
                    .try_reserve_exact(count)
                    .map_err(|_| PhysicalError::Allocation)?;
            }
            if decimal_i64 {
                payload::decimal_i64(&buffer, count, &mut work, control)?;
            } else {
                payload::plain(
                    &buffer,
                    Scalar {
                        count,
                        kind: physical,
                        layout,
                    },
                    limits,
                    &mut work,
                    control,
                    if physical == Type::BYTE_ARRAY {
                        Some(&mut lengths)
                    } else {
                        None
                    },
                )?;
            }
            buffers_owned = add(buffers_owned, buffer.capacity(), "owned-bytes")?;
            dictionary = Some(Dictionary {
                entries: count,
                lengths,
            });
            out.dictionary_bytes = decoded as u64;
            out.dictionary_values = count as u64;
            out.pages
                .try_reserve_exact(1)
                .map_err(|_| PhysicalError::Allocation)?;
            out.pages.push(CheckedPage {
                page: Page::DictionaryPage {
                    buf: Bytes::from(buffer),
                    num_values: count as u32,
                    encoding: Encoding::PLAIN,
                    is_sorted: dictionary_header.is_sorted.unwrap_or(false),
                },
                num_rows: 0,
            });
        } else {
            if !data_seen && absolute != expected_data_offset {
                return Err(invalid("data-offset"));
            }
            data_seen = true;
            let (
                count,
                value_encoding,
                rep_encoding,
                def_encoding,
                rep_bytes,
                def_bytes,
                compressed,
            ) = if header.type_ == PageType::DATA_PAGE {
                let h = header
                    .data_page_header
                    .as_ref()
                    .ok_or(invalid("data-header"))?;
                (
                    page_value(h.num_values, "page-values")?,
                    encoding(h.encoding.0)?,
                    h.repetition_level_encoding.0,
                    h.definition_level_encoding.0,
                    None,
                    None,
                    true,
                )
            } else if header.type_ == PageType::DATA_PAGE_V2 {
                let h = header
                    .data_page_header_v2
                    .as_ref()
                    .ok_or(invalid("v2-header"))?;
                (
                    page_value(h.num_values, "page-values")?,
                    encoding(h.encoding.0)?,
                    3,
                    3,
                    Some(page_value(h.repetition_levels_byte_length, "v2-levels")?),
                    Some(page_value(h.definition_levels_byte_length, "v2-levels")?),
                    h.is_compressed.unwrap_or(true),
                )
            } else {
                return Err(PhysicalError::Unsupported("page-type"));
            };
            if count == 0 {
                return Err(invalid("empty-data-page"));
            }
            let next_values = add(out.levels.len(), count, "column-values")?;
            if next_values > values {
                return Err(invalid("column-value-total"));
            }
            if max_rep > 0 && rep_encoding != 3
                || max_def > 0 && def_encoding != 3
                || max_rep == 0 && !matches!(rep_encoding, 3 | 4)
                || max_def == 0 && !matches!(def_encoding, 3 | 4)
            {
                return Err(PhysicalError::Unsupported("level-encoding"));
            }
            let prefix = match (rep_bytes, def_bytes) {
                (Some(r), Some(d)) => add(r, d, "v2-levels")?,
                _ => 0,
            };
            if prefix > stored || prefix > decoded {
                return Err(invalid("v2-level-extent"));
            }
            let buffer = decompress(body, decoded, prefix, compressed, chunk, &mut work, control)?;
            let (rep, def, value_bytes) =
                split_levels(&buffer, max_rep, max_def, rep_bytes, def_bytes)?;
            let level_start = out.levels.len();
            out.levels.resize(next_values, Level::default());
            let levels = &mut out.levels[level_start..];
            payload::levels(rep, max_rep, levels, true, &mut work, control)?;
            payload::levels(def, max_def, levels, false, &mut work, control)?;
            if levels[0].rep != 0 {
                return Err(PhysicalError::Unsupported("split-page-record"));
            }
            let mut rows = 0usize;
            let mut non_null = 0usize;
            let mut row_values = 0usize;
            for level in levels.iter() {
                work.step(1, control)?;
                if level.rep == 0 {
                    rows += 1;
                    row_values = 0;
                }
                row_values += 1;
                if row_values > limits.max_values_per_row {
                    return Err(PhysicalError::Limit("values-per-row"));
                }
                non_null += usize::from(level.def == max_def);
            }
            if let Some(h) = &header.data_page_header_v2
                && (page_value(h.num_rows, "v2-rows")? != rows
                    || page_value(h.num_nulls, "v2-nulls")? != count - non_null)
            {
                return Err(invalid("v2-observed-counts"));
            }
            let expanded = match value_encoding {
                Encoding::RLE if physical == Type::BOOLEAN => {
                    payload::boolean_rle(value_bytes, non_null, &mut work, control)?;
                    0
                }
                Encoding::PLAIN if decimal_i64 => {
                    payload::decimal_i64(value_bytes, non_null, &mut work, control)?
                }
                Encoding::PLAIN => payload::plain(
                    value_bytes,
                    Scalar {
                        count: non_null,
                        kind: physical,
                        layout,
                    },
                    limits,
                    &mut work,
                    control,
                    None,
                )?,
                Encoding::PLAIN_DICTIONARY | Encoding::RLE_DICTIONARY => {
                    let dictionary = dictionary
                        .as_ref()
                        .ok_or(invalid("dictionary-before-reference"))?;
                    payload::dictionary_indices(
                        value_bytes,
                        non_null,
                        dictionary.entries,
                        &dictionary.lengths,
                        limits,
                        &mut work,
                        control,
                    )?
                }
                _ => return Err(PhysicalError::Unsupported("value-encoding")),
            };
            out.expanded_binary_bytes = out
                .expanded_binary_bytes
                .checked_add(expanded as u64)
                .ok_or(PhysicalError::Limit("expanded-binary"))?;
            if out.expanded_binary_bytes > limits.max_expanded_binary_bytes as u64 {
                return Err(PhysicalError::Limit("expanded-binary"));
            }
            out.num_rows = out
                .num_rows
                .checked_add(rows as u64)
                .ok_or(invalid("row-total"))?;
            buffers_owned = add(buffers_owned, buffer.capacity(), "owned-bytes")?;
            let buf = Bytes::from(buffer);
            // Absent level streams have no decoder; normalize their unused
            // historical BIT_PACKED tag to RLE in this private Arrow handoff.
            let page = if header.type_ == PageType::DATA_PAGE {
                Page::DataPage {
                    buf,
                    num_values: count as u32,
                    encoding: value_encoding,
                    def_level_encoding: Encoding::RLE,
                    rep_level_encoding: Encoding::RLE,
                    statistics: None,
                }
            } else {
                Page::DataPageV2 {
                    buf,
                    num_values: count as u32,
                    encoding: value_encoding,
                    num_nulls: (count - non_null) as u32,
                    num_rows: rows as u32,
                    def_levels_byte_len: def_bytes.unwrap_or(0) as u32,
                    rep_levels_byte_len: rep_bytes.unwrap_or(0) as u32,
                    is_compressed: false,
                    statistics: None,
                }
            };
            out.pages
                .try_reserve_exact(1)
                .map_err(|_| PhysicalError::Allocation)?;
            out.pages.push(CheckedPage {
                page,
                num_rows: rows as u32,
            });
        }
        out.decoded_bytes = total_decoded as u64;
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
    }
    if out.levels.len() != values
        || out.decoded_bytes != declared_decoded as u64
        || dictionary_offset.is_some() && dictionary.is_none()
        || values == 0 && !out.pages.is_empty()
    {
        return Err(invalid("column-final-counts"));
    }
    out.num_values = values as u64;
    out.work_steps = work.steps();
    // Vec capacities and one conservative shared Bytes owner policy per Page.
    out.owned_bytes = buffers_owned
        .checked_add(
            out.pages
                .capacity()
                .checked_mul(size_of::<CheckedPage>())
                .ok_or(invalid("owned-bytes"))?,
        )
        .and_then(|n| n.checked_add(out.levels.capacity().checked_mul(size_of::<Level>())?))
        .and_then(|n| n.checked_add(out.pages.len().checked_mul(5 * size_of::<usize>())?))
        .ok_or(invalid("owned-bytes"))? as u64;
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    Ok(out)
}

fn check_crc<C: PhysicalControl>(
    header: &PageHeader,
    body: &[u8],
    work: &mut Work,
    control: &mut C,
) -> Result<(), C> {
    if let Some(expected) = header.crc {
        let mut crc = crc32fast::Hasher::new();
        for bytes in body.chunks(64 * 1024) {
            work.step(bytes.len(), control)?;
            crc.update(bytes);
        }
        if crc.finalize() != expected as u32 {
            return Err(invalid("page-crc"));
        }
    }
    Ok(())
}
fn decompress<C: PhysicalControl>(
    stored: &[u8],
    expected: usize,
    prefix: usize,
    compressed: bool,
    chunk: &ColumnChunkMetaData,
    work: &mut Work,
    control: &mut C,
) -> Result<Vec<u8>, C> {
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    let snappy = compressed && chunk.compression_codec() == CompressionCodec::SNAPPY;
    let gzip = compressed && chunk.compression_codec() == CompressionCodec::GZIP;
    let encoded = snappy || gzip;
    if prefix > expected || prefix > stored.len() {
        return Err(invalid("v2-level-extent"));
    }
    let input = &stored[prefix..];
    let decode = encoded && (expected != prefix || !input.is_empty() || gzip && prefix == 0);
    if !encoded && stored.len() != expected {
        return Err(invalid("uncompressed-size"));
    }
    // Snappy's own declared output must agree before reserving the output.
    // A V2 all-null value segment may be empty and need no codec operation.
    if decode && snappy {
        let declared = snap::raw::decompress_len(input).map_err(|_| invalid("snappy-payload"))?;
        if declared != expected - prefix {
            return Err(invalid("snappy-output-size"));
        }
    }
    let gzip_frame = if decode && gzip {
        Some(super::gzip::preflight(
            input,
            expected - prefix,
            work,
            control,
        )?)
    } else {
        None
    };
    let mut result = Vec::new();
    result
        .try_reserve_exact(expected)
        .map_err(|_| PhysicalError::Allocation)?;
    if !encoded {
        for bytes in stored.chunks(64 * 1024) {
            work.step(bytes.len(), control)?;
            result.extend_from_slice(bytes);
        }
    } else {
        for bytes in stored[..prefix].chunks(64 * 1024) {
            work.step(bytes.len(), control)?;
            result.extend_from_slice(bytes);
        }
        if decode {
            if gzip {
                while result.len() < expected {
                    let next = (result.len() + 64 * 1024).min(expected);
                    work.step(next - result.len(), control)?;
                    result.resize(next, 0);
                }
            } else {
                result.resize(expected, 0);
            }
            control.checkpoint().map_err(PhysicalError::Interrupted)?;
            if let Some(frame) = gzip_frame {
                frame.inflate(&mut result[prefix..], work, control)?;
            } else {
                let decoded = snap::raw::Decoder::new().decompress(input, &mut result[prefix..]);
                control.checkpoint().map_err(PhysicalError::Interrupted)?;
                let actual = decoded.map_err(|_| invalid("snappy-payload"))?;
                if actual != expected - prefix {
                    return Err(invalid("snappy-output-size"));
                }
            }
        }
        if result.len() != expected {
            return Err(invalid(if gzip {
                "gzip-output-size"
            } else {
                "snappy-output-size"
            }));
        }
        if snappy {
            work.step(stored.len().saturating_add(expected), control)?;
        }
    }
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    Ok(result)
}

type LevelSlices<'a> = (&'a [u8], &'a [u8], &'a [u8]);

fn split_levels<E>(
    bytes: &[u8],
    max_rep: i16,
    max_def: i16,
    rep: Option<usize>,
    def: Option<usize>,
) -> std::result::Result<LevelSlices<'_>, PhysicalError<E>> {
    if let (Some(r), Some(d)) = (rep, def) {
        if max_rep == 0 && r != 0 || max_def == 0 && d != 0 {
            return Err(invalid("unused-level-stream"));
        }
        let end = add(r, d, "v2-levels")?;
        return Ok((
            bytes.get(..r).ok_or(invalid("v2-levels"))?,
            bytes.get(r..end).ok_or(invalid("v2-levels"))?,
            bytes.get(end..).ok_or(invalid("v2-levels"))?,
        ));
    }
    fn take<E>(
        bytes: &[u8],
        at: &mut usize,
        present: bool,
    ) -> std::result::Result<std::ops::Range<usize>, PhysicalError<E>> {
        if !present {
            return Ok(*at..*at);
        }
        let end = add(*at, 4, "v1-levels")?;
        let prefix: [u8; 4] = bytes
            .get(*at..end)
            .ok_or(invalid("v1-levels"))?
            .try_into()
            .map_err(|_| invalid("v1-levels"))?;
        let length =
            usize::try_from(i32::from_le_bytes(prefix)).map_err(|_| invalid("v1-levels"))?;
        let value_end = add(end, length, "v1-levels")?;
        if value_end > bytes.len() {
            return Err(invalid("v1-levels"));
        }
        *at = value_end;
        Ok(end..value_end)
    }
    let mut at = 0;
    let r = take(bytes, &mut at, max_rep > 0)?;
    let d = take(bytes, &mut at, max_def > 0)?;
    Ok((&bytes[r], &bytes[d], &bytes[at..]))
}

#[cfg(test)]
#[path = "pages_tests.rs"]
mod tests;
