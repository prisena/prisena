//! Source-neutral ORC metadata inspection under explicit resource bounds.
//!
//! The production path uses only the published ORC protobuf messages. It never
//! constructs that dependency's reader, schema converter or decompressor.
//! Capture succeeds completely or returns an error; it never publishes a
//! partial directory. Nullability is absent because schema metadata alone
//! does not establish it.

mod compression;
#[cfg(any(test, feature = "test-support"))]
mod fixtures;
mod index;
mod rows;
#[cfg(any(test, feature = "test-support"))]
pub use fixtures::test_rich_fixture_bytes;
mod wire;

#[cfg(any(test, feature = "test-support"))]
pub use index::fixtures as index_fixtures;
pub use index::{
    BloomSummary, IndexDetail, IndexKind, IndexPayload, IndexReadBudget, IndexStreamRequest,
    inspect_index_stream,
};
pub use orc_rust::bounded::{
    BoundedArrowReader as OrcBatchReader, Checkpoint as OrcReaderCheckpoint,
    ReaderLimits as OrcReaderLimits,
};
pub use orc_rust::reader::ChunkReader as OrcChunkReader;
pub use rows::{OrcReadBinding, OrcReadCapture};

use std::io::{Read, Seek, SeekFrom};
use std::mem::size_of;

pub use orc_rust::proto::{self, CompressionKind};
use prost::Message;

/// Largest row count represented exactly by the Inspection Document and
/// Preview's JavaScript numeric contracts. This ceiling is not configurable.
pub const MAX_EXACT_ROW_COUNT: u64 = 9_007_199_254_740_991;

/// Frozen per-Open limits. Source and decoded bytes are cumulative, including
/// every stripe footer. Stream counts are cumulative across all stripes.
///
/// Metadata working storage is bounded by stored input, decoded bytes,
/// protobuf allocation admission and the retained allowance. Each compression
/// workspace is at most 8 MiB (plus the bounded codec's own fixed workspace).
#[derive(Clone, Debug)]
pub struct OrcOpenBudget {
    pub max_source_bytes: u64,
    pub max_decoded_bytes: u64,
    pub max_retained_bytes: u64,
    pub max_stripes: usize,
    pub max_types: usize,
    pub max_streams: usize,
    pub max_depth: usize,
    pub max_string_bytes: usize,
}

impl Default for OrcOpenBudget {
    fn default() -> Self {
        Self {
            max_source_bytes: 64 * 1024 * 1024,
            max_decoded_bytes: 64 * 1024 * 1024,
            max_retained_bytes: 64 * 1024 * 1024,
            max_stripes: 16_384,
            max_types: 4_096,
            max_streams: 262_144,
            max_depth: 32,
            max_string_bytes: 65_536,
        }
    }
}

impl OrcOpenBudget {
    fn validate(&self) -> Result<(), String> {
        if [
            self.max_source_bytes,
            self.max_decoded_bytes,
            self.max_retained_bytes,
        ]
        .into_iter()
        .any(|value| value == 0 || value > 512 * 1024 * 1024)
            || self.max_stripes == 0
            || self.max_stripes > 100_000
            || self.max_types == 0
            || self.max_types > 65_536
            || self.max_streams == 0
            || self.max_streams > 1_000_000
            || self.max_depth == 0
            || self.max_depth > 64
            || self.max_string_bytes == 0
            || self.max_string_bytes > 1024 * 1024
        {
            return Err("ORC Open limits must be positive and within the parser's hard ceilings (512 MiB, 100000 stripes, 65536 types, 1000000 streams, depth 64, 1 MiB strings)".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrcInspection {
    pub file_size: u64,
    pub total_rows: u64,
    pub compression: String,
    pub compression_block_size: u64,
    pub schema: Vec<OrcField>,
    pub stripes: Vec<OrcStripe>,
    pub metadata: Vec<(String, Vec<u8>)>,
    pub version: Vec<u32>,
    pub writer: Option<u32>,
    pub writer_version: Option<u32>,
    pub row_index_stride: Option<u32>,
    pub source_bytes: u64,
}

impl OrcInspection {
    /// Conservative owned capacity, including collection spare capacity and
    /// struct storage. It excludes allocator bookkeeping and process RSS.
    pub fn retained_bytes(&self) -> u64 {
        let mut total = size_of::<Self>() as u64
            + self.compression.capacity() as u64
            + (self.schema.capacity() * size_of::<OrcField>()) as u64
            + (self.stripes.capacity() * size_of::<OrcStripe>()) as u64
            + (self.metadata.capacity() * size_of::<(String, Vec<u8>)>()) as u64
            + (self.version.capacity() * size_of::<u32>()) as u64;
        for field in &self.schema {
            total += field.name.capacity() as u64
                + field.path.capacity() as u64
                + field.kind.capacity() as u64
                + (field.children.capacity() * size_of::<u32>()) as u64;
        }
        for stripe in &self.stripes {
            total += (stripe.streams.capacity() * size_of::<OrcStream>()) as u64
                + (stripe.encodings.capacity() * size_of::<String>()) as u64;
            total += stripe
                .streams
                .iter()
                .map(|stream| stream.kind.capacity() as u64)
                .sum::<u64>();
            total += stripe
                .encodings
                .iter()
                .map(|encoding| encoding.capacity() as u64)
                .sum::<u64>();
        }
        for (name, value) in &self.metadata {
            total += name.capacity() as u64 + value.capacity() as u64;
        }
        total
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrcField {
    pub id: u32,
    pub parent: Option<u32>,
    pub name: String,
    pub path: String,
    pub kind: String,
    pub children: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrcStripe {
    pub ordinal: u32,
    pub offset: u64,
    pub index_length: u64,
    pub data_length: u64,
    pub footer_length: u64,
    pub rows: u64,
    pub streams: Vec<OrcStream>,
    /// One encoding name for every column, indexed by schema column id.
    pub encodings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrcStream {
    pub ordinal: u32,
    pub column: u32,
    pub kind: String,
    /// Absolute source-file position, including the compression framing when
    /// compression is enabled. No decoded offset is inferred.
    pub offset: u64,
    pub length: u64,
}

struct Capture<'a, R> {
    reader: &'a mut R,
    file_size: u64,
    budget: &'a OrcOpenBudget,
    checkpoint: &'a mut dyn FnMut() -> Result<(), String>,
    source_bytes: u64,
    decoded_bytes: u64,
    protobuf_bytes: u64,
}

impl<R: Read + Seek> Capture<'_, R> {
    fn read(&mut self, offset: u64, length: u64) -> Result<Vec<u8>, String> {
        (self.checkpoint)()?;
        checked_end(offset, length, self.file_size, "metadata read")?;
        let admitted = self
            .source_bytes
            .checked_add(length)
            .ok_or("ORC metadata source-read counter overflow")?;
        if admitted > self.budget.max_source_bytes {
            return Err("ORC metadata exceeds the source-read byte budget".into());
        }
        let length = usize::try_from(length).map_err(|_| "ORC read does not fit this platform")?;
        let mut bytes = allocate(length)?;
        self.reader
            .seek(SeekFrom::Start(offset))
            .map_err(|error| format!("Cannot seek ORC metadata: {error}"))?;
        let mut position = 0;
        while position < bytes.len() {
            (self.checkpoint)()?;
            let end = bytes.len().min(position + 64 * 1024);
            let count = self
                .reader
                .read(&mut bytes[position..end])
                .map_err(|error| format!("Cannot read ORC metadata: {error}"))?;
            self.source_bytes += count as u64;
            if count == 0 {
                return Err("ORC source ended inside a declared metadata extent".into());
            }
            position += count;
        }
        Ok(bytes)
    }

    fn section(
        &mut self,
        offset: u64,
        length: u64,
        kind: CompressionKind,
        block_size: u64,
        message: wire::Kind,
    ) -> Result<Vec<u8>, String> {
        let stored = self.read(offset, length)?;
        let remaining = self.budget.max_decoded_bytes - self.decoded_bytes;
        let decoded = compression::decode(&stored, kind, block_size, remaining, self.checkpoint)?;
        self.decoded_bytes += decoded.len() as u64;
        let allocated = wire::validate(&decoded, message, self.budget, self.checkpoint)?;
        self.protobuf_bytes = self
            .protobuf_bytes
            .checked_add(allocated)
            .ok_or("ORC protobuf allocation counter overflow")?;
        if self.protobuf_bytes > self.budget.max_decoded_bytes {
            return Err(
                "ORC protobuf materialization exceeds the decoded-allocation budget".into(),
            );
        }
        Ok(decoded)
    }
}

pub(crate) fn allocate(length: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|_| "Cannot reserve bounded ORC metadata storage")?;
    bytes.resize(length, 0);
    Ok(bytes)
}

fn checked_end(offset: u64, length: u64, limit: u64, subject: &str) -> Result<u64, String> {
    let end = offset
        .checked_add(length)
        .ok_or_else(|| format!("ORC {subject} extent overflows"))?;
    if end > limit {
        return Err(format!(
            "ORC {subject} extent is outside its containing range"
        ));
    }
    Ok(end)
}

fn required(value: Option<u64>, field: &str) -> Result<u64, String> {
    value.ok_or_else(|| format!("ORC metadata is missing {field}"))
}

/// Inspect one source using checked positional metadata reads. The caller owns
/// source identity/revision and runs this synchronous parser on a blocking
/// worker. Its checkpoint is called before reads and between bounded decoding,
/// protobuf and schema work units; cancellation propagates without alteration.
pub fn inspect<R: Read + Seek>(
    reader: &mut R,
    file_size: u64,
    budget: &OrcOpenBudget,
    checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<OrcInspection, String> {
    inspect_inner(reader, file_size, budget, checkpoint, false).map(|capture| capture.inspection)
}

/// Capture metadata plus an optional checked row binding. A row mapping or
/// temporal-policy refusal leaves the metadata inspection available.
pub fn inspect_for_rows<R: Read + Seek>(
    reader: &mut R,
    file_size: u64,
    budget: &OrcOpenBudget,
    checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<OrcReadCapture, String> {
    inspect_inner(reader, file_size, budget, checkpoint, true)
}

fn inspect_inner<R: Read + Seek>(
    reader: &mut R,
    file_size: u64,
    budget: &OrcOpenBudget,
    checkpoint: &mut dyn FnMut() -> Result<(), String>,
    retain_rows: bool,
) -> Result<OrcReadCapture, String> {
    budget.validate()?;
    checkpoint()?;
    if file_size < 4 {
        return Err("ORC source is too short to contain a header and postscript".into());
    }
    let mut capture = Capture {
        reader,
        file_size,
        budget,
        checkpoint,
        source_bytes: 0,
        decoded_bytes: 0,
        protobuf_bytes: 0,
    };
    if capture.read(0, 3)? != b"ORC" {
        return Err("ORC source does not begin with its ORC magic header".into());
    }
    let postscript_length = u64::from(capture.read(file_size - 1, 1)?[0]);
    if postscript_length == 0 || postscript_length > file_size - 4 {
        return Err("ORC postscript length is invalid or overlaps the header".into());
    }
    let postscript_offset = file_size - 1 - postscript_length;
    let postscript_bytes = capture.read(postscript_offset, postscript_length)?;
    capture.protobuf_bytes = wire::validate(
        &postscript_bytes,
        wire::Kind::PostScript,
        budget,
        capture.checkpoint,
    )?;
    let postscript = proto::PostScript::decode(postscript_bytes.as_slice())
        .map_err(|error| format!("Invalid ORC postscript: {error}"))?;
    if postscript
        .magic
        .as_deref()
        .is_some_and(|magic| magic != "ORC")
    {
        return Err("ORC postscript magic disagrees with the file header".into());
    }
    if postscript.version != [0, 11] && postscript.version != [0, 12] {
        return Err(format!(
            "Unsupported ORC version {:?}; only 0.11 and 0.12 are supported",
            postscript.version
        ));
    }
    if postscript.stripe_statistics_length.unwrap_or(0) != 0 {
        return Err("Encrypted or ORC v2 stripe statistics are not supported".into());
    }
    let compression = CompressionKind::try_from(postscript.compression.unwrap_or(0))
        .map_err(|_| "ORC postscript declares an unknown compression codec")?;
    if compression == CompressionKind::Lzo {
        return Err(
            "ORC LZO compression is not supported; use NONE, ZLIB, SNAPPY, LZ4 or ZSTD".into(),
        );
    }
    let compression_block_size = postscript.compression_block_size.unwrap_or(256 * 1024);
    if compression_block_size == 0 || compression_block_size > 8 * 1024 * 1024 {
        return Err("ORC compression block size must be between 1 byte and 8 MiB".into());
    }
    let footer_length = required(postscript.footer_length, "footer length")?;
    let metadata_length = postscript.metadata_length.unwrap_or(0);
    let footer_offset = postscript_offset
        .checked_sub(footer_length)
        .ok_or("ORC footer length exceeds the source extent")?;
    let metadata_offset = footer_offset
        .checked_sub(metadata_length)
        .filter(|offset| *offset >= 3)
        .ok_or("ORC tail metadata overlaps the file header")?;
    let footer_bytes = capture.section(
        footer_offset,
        footer_length,
        compression,
        compression_block_size,
        wire::Kind::Footer,
    )?;
    let footer = proto::Footer::decode(footer_bytes.as_slice())
        .map_err(|error| format!("Invalid ORC footer: {error}"))?;
    drop(footer_bytes);
    if footer.encryption.is_some() {
        return Err("Encrypted ORC files are not supported".into());
    }
    let header_length = footer.header_length.unwrap_or(3);
    if header_length < 3 || header_length > metadata_offset {
        return Err("ORC declared header length is outside the source content".into());
    }
    if let Some(content_length) = footer.content_length {
        // ORC implementations use content length as the absolute end position
        // of stripe content (including the header), not as a stripe-byte sum.
        if content_length != metadata_offset {
            return Err("ORC content length disagrees with the metadata boundary".into());
        }
    }
    let schema = schema(&footer.types, budget, capture.checkpoint)?;
    if !footer.statistics.is_empty() && footer.statistics.len() != schema.len() {
        return Err("ORC file statistics count disagrees with the schema column count".into());
    }
    if metadata_length != 0 {
        let metadata_bytes = capture.section(
            metadata_offset,
            metadata_length,
            compression,
            compression_block_size,
            wire::Kind::Metadata,
        )?;
        // Statistics are preflighted but not materialized or presented as
        // values. Inventory and statistics absence remain distinct evidence.
        let stripe_count = wire::count_metadata_stripes(&metadata_bytes)?;
        if stripe_count != 0 && stripe_count != footer.stripes.len() {
            return Err("ORC stripe statistics count disagrees with the stripe directory".into());
        }
    }
    let total_rows = required(footer.number_of_rows, "file row count")?;
    if total_rows > MAX_EXACT_ROW_COUNT {
        return Err(format!(
            "ORC file row count {total_rows} exceeds the exact presentation limit of {MAX_EXACT_ROW_COUNT} rows"
        ));
    }
    let mut inspection = OrcInspection {
        file_size,
        total_rows,
        compression: compression.as_str_name().into(),
        compression_block_size,
        schema,
        stripes: Vec::with_capacity(footer.stripes.len()),
        metadata: footer
            .metadata
            .iter()
            .map(|item| {
                (
                    item.name.clone().unwrap_or_default(),
                    item.value.clone().unwrap_or_default(),
                )
            })
            .collect(),
        version: postscript.version.clone(),
        writer: footer.writer,
        writer_version: postscript.writer_version,
        row_index_stride: footer.row_index_stride,
        source_bytes: 0,
    };
    if inspection.retained_bytes() > budget.max_retained_bytes {
        return Err("ORC schema and metadata exceed the retained-byte budget".into());
    }
    let mut prior_end = header_length;
    let mut observed_rows = 0_u64;
    let mut total_streams = 0_usize;
    let mut stripe_footers = Vec::new();
    for (ordinal, stripe) in footer.stripes.iter().enumerate() {
        (capture.checkpoint)()?;
        if !stripe.encrypted_local_keys.is_empty() || stripe.encrypt_stripe_id.is_some() {
            return Err("Encrypted ORC stripes are not supported".into());
        }
        let offset = required(stripe.offset, "stripe offset")?;
        let index_length = required(stripe.index_length, "stripe index length")?;
        let data_length = required(stripe.data_length, "stripe data length")?;
        let footer_length = required(stripe.footer_length, "stripe footer length")?;
        let rows = required(stripe.number_of_rows, "stripe row count")?;
        if offset < prior_end {
            return Err("ORC stripes overlap or are not in source order".into());
        }
        let data_offset = checked_end(offset, index_length, metadata_offset, "stripe index")?;
        let footer_offset = checked_end(data_offset, data_length, metadata_offset, "stripe data")?;
        prior_end = checked_end(
            footer_offset,
            footer_length,
            metadata_offset,
            "stripe footer",
        )?;
        observed_rows = observed_rows
            .checked_add(rows)
            .ok_or("ORC stripe row-count sum overflows")?;
        let stripe_bytes = capture.section(
            footer_offset,
            footer_length,
            compression,
            compression_block_size,
            wire::Kind::StripeFooter,
        )?;
        let stripe_footer = proto::StripeFooter::decode(stripe_bytes.as_slice())
            .map_err(|error| format!("Invalid ORC stripe {ordinal} footer: {error}"))?;
        if !stripe_footer.encryption.is_empty() {
            return Err("Encrypted ORC stripe footer variants are not supported".into());
        }
        total_streams = total_streams
            .checked_add(stripe_footer.streams.len())
            .ok_or("ORC stream count overflows")?;
        if total_streams > budget.max_streams {
            return Err("ORC stream directory exceeds the stream-count budget".into());
        }
        if stripe_footer.columns.len() != inspection.schema.len() {
            return Err(format!(
                "ORC stripe {ordinal} encoding count disagrees with its schema columns"
            ));
        }
        let encodings = stripe_footer
            .columns
            .iter()
            .map(|column| {
                let kind = proto::column_encoding::Kind::try_from(column.kind.unwrap_or(0))
                    .map_err(|_| "ORC stripe declares an unknown column encoding".to_owned())?;
                Ok(kind.as_str_name().to_owned())
            })
            .collect::<Result<Vec<_>, String>>()?;
        let streams = streams(
            &stripe_footer.streams,
            offset,
            data_offset,
            footer_offset,
            inspection.schema.len(),
            capture.checkpoint,
        )?;
        inspection.stripes.push(OrcStripe {
            ordinal: ordinal as u32,
            offset,
            index_length,
            data_length,
            footer_length,
            rows,
            streams,
            encodings,
        });
        if retain_rows {
            stripe_footers.push(stripe_footer);
        }
        if inspection.retained_bytes() > budget.max_retained_bytes {
            return Err("ORC stripe directory exceeds the retained-byte budget".into());
        }
    }
    if observed_rows != total_rows {
        return Err("ORC stripe row counts disagree with the file row count".into());
    }
    (capture.checkpoint)()?;
    inspection.source_bytes = capture.source_bytes;
    let binding = if retain_rows {
        rows::bind(
            file_size,
            metadata_offset,
            postscript_length,
            postscript,
            footer,
            stripe_footers,
        )
    } else {
        Err("Row binding was not requested for this metadata-only capture".into())
    };
    let result = OrcReadCapture {
        inspection,
        binding,
    };
    if retain_rows && result.retained_bytes() > budget.max_retained_bytes {
        return Err(
            "ORC inspection and checked row metadata exceed the retained-byte budget".into(),
        );
    }
    (capture.checkpoint)()?;
    Ok(result)
}

fn streams(
    entries: &[proto::Stream],
    offset: u64,
    data_offset: u64,
    footer_offset: u64,
    columns: usize,
    checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<Vec<OrcStream>, String> {
    let mut position = offset;
    let mut result = Vec::with_capacity(entries.len());
    let mut seen = std::collections::BTreeSet::new();
    for (ordinal, stream) in entries.iter().enumerate() {
        checkpoint()?;
        let kind = proto::stream::Kind::try_from(stream.kind.unwrap_or(0))
            .map_err(|_| "ORC stream declares an unknown kind")?;
        let column = stream.column.ok_or("ORC stream is missing its column id")?;
        if column as usize >= columns || !seen.insert((column, kind as i32)) {
            return Err("ORC stream column is outside the schema or its kind is duplicated".into());
        }
        let index = matches!(
            kind,
            proto::stream::Kind::RowIndex
                | proto::stream::Kind::BloomFilter
                | proto::stream::Kind::BloomFilterUtf8
        );
        if matches!(
            kind,
            proto::stream::Kind::EncryptedIndex
                | proto::stream::Kind::EncryptedData
                | proto::stream::Kind::StripeStatistics
                | proto::stream::Kind::FileStatistics
        ) {
            return Err("Encrypted or virtual ORC streams are not supported".into());
        }
        if (index && position > data_offset) || (!index && position < data_offset) {
            return Err("ORC stream kind disagrees with its index/data region".into());
        }
        let length = required(stream.length, "stream length")?;
        let end = checked_end(
            position,
            length,
            if index { data_offset } else { footer_offset },
            "stream",
        )?;
        result.push(OrcStream {
            ordinal: ordinal as u32,
            column,
            kind: kind.as_str_name().into(),
            offset: position,
            length,
        });
        position = end;
    }
    if position != footer_offset {
        return Err("ORC stream lengths do not cover the stripe's index and data regions".into());
    }
    Ok(result)
}

fn schema(
    types: &[proto::Type],
    budget: &OrcOpenBudget,
    checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<Vec<OrcField>, String> {
    use proto::r#type::Kind;
    if types.is_empty() || types.len() > budget.max_types {
        return Err("ORC schema is empty or exceeds the type-count budget".into());
    }
    let mut result = Vec::with_capacity(types.len());
    let mut parents = vec![None; types.len()];
    let mut names = vec![String::new(); types.len()];
    names[0] = "root".into();
    for (id, field) in types.iter().enumerate() {
        checkpoint()?;
        let kind = Kind::try_from(field.kind.ok_or("ORC schema type is missing its kind")?)
            .map_err(|_| "ORC schema declares an unknown type kind")?;
        if id == 0 && kind != Kind::Struct {
            return Err("ORC schema root must be a STRUCT".into());
        }
        let arity_valid = match kind {
            Kind::List => field.subtypes.len() == 1 && field.field_names.is_empty(),
            Kind::Map => field.subtypes.len() == 2 && field.field_names.is_empty(),
            Kind::Struct => field.field_names.len() == field.subtypes.len(),
            Kind::Union => !field.subtypes.is_empty() && field.field_names.is_empty(),
            _ => field.subtypes.is_empty() && field.field_names.is_empty(),
        };
        if !arity_valid {
            return Err(format!(
                "ORC column {id} has invalid {} children",
                kind.as_str_name()
            ));
        }
        if matches!(kind, Kind::Char | Kind::Varchar) && field.maximum_length.unwrap_or(0) == 0 {
            return Err(format!(
                "ORC column {id} is missing a positive character length"
            ));
        }
        if kind == Kind::Decimal {
            let precision = field.precision.unwrap_or(38);
            let scale = field.scale.unwrap_or(10);
            if precision == 0 || precision > 38 || scale > precision {
                return Err(format!(
                    "ORC column {id} has invalid decimal precision/scale"
                ));
            }
        }
        for (child_index, &child_id) in field.subtypes.iter().enumerate() {
            let child = child_id as usize;
            if child == 0 || child >= types.len() || parents[child].replace(id as u32).is_some() {
                return Err("ORC schema has an invalid, shared or cyclic subtype reference".into());
            }
            let name = match kind {
                Kind::Struct => field.field_names[child_index].clone(),
                Kind::List => "element".into(),
                Kind::Map if child_index == 0 => "key".into(),
                Kind::Map => "value".into(),
                Kind::Union => format!("member{child_index}"),
                _ => return Err("ORC primitive type unexpectedly has child columns".into()),
            };
            names[child] = name;
        }
        let mut label = kind.as_str_name().to_owned();
        if matches!(kind, Kind::Char | Kind::Varchar) {
            label.push_str(&format!("({})", field.maximum_length.unwrap_or(0)));
        } else if kind == Kind::Decimal {
            label.push_str(&format!(
                "({},{})",
                field.precision.unwrap_or(38),
                field.scale.unwrap_or(10)
            ));
        }
        result.push(OrcField {
            id: id as u32,
            parent: None,
            name: String::new(),
            path: String::new(),
            kind: label,
            children: field.subtypes.clone(),
        });
    }
    // ORC assigns type ids by pre-order traversal. Enforce this before the
    // Document adapter consumes its parent-before-child schema inventory.
    let mut pending = vec![0_usize];
    let mut expected = 0_usize;
    while let Some(id) = pending.pop() {
        checkpoint()?;
        if id != expected {
            return Err("ORC schema column ids are not in tree pre-order".into());
        }
        expected += 1;
        pending.extend(
            result[id]
                .children
                .iter()
                .rev()
                .map(|&child| child as usize),
        );
    }
    if expected != types.len() {
        return Err("ORC schema contains an unreachable column".into());
    }
    let mut retained_estimate = (result.capacity() * size_of::<OrcField>()) as u64;
    for (id, field) in result.iter_mut().enumerate() {
        checkpoint()?;
        let mut lineage = Vec::new();
        let mut cursor = id;
        loop {
            lineage.push(cursor);
            if lineage.len() > budget.max_depth {
                return Err("ORC schema exceeds its depth budget or contains a cycle".into());
            }
            match parents[cursor] {
                Some(parent) => cursor = parent as usize,
                None if cursor == 0 => break,
                None => return Err("ORC schema contains an unreachable column".into()),
            }
        }
        let path_length = lineage
            .iter()
            .try_fold(0_usize, |total, &column| {
                total.checked_add(names[column].len() + 1)
            })
            .ok_or("ORC schema path length overflows")?;
        if path_length > budget.max_string_bytes {
            return Err("ORC schema path exceeds the string-byte budget".into());
        }
        retained_estimate = retained_estimate
            .checked_add(
                path_length as u64
                    + names[id].len() as u64
                    + field.kind.capacity() as u64
                    + (field.children.capacity() * size_of::<u32>()) as u64,
            )
            .ok_or("ORC schema retained-byte estimate overflows")?;
        if retained_estimate > budget.max_retained_bytes {
            return Err("ORC schema exceeds the retained-byte budget".into());
        }
        field.parent = parents[id];
        // Keep names until every descendant has formed its path below.
        field.name = names[id].clone();
        field.path = lineage
            .iter()
            .rev()
            .map(|&column| names[column].as_str())
            .collect::<Vec<_>>()
            .join(".");
    }
    Ok(result)
}

#[cfg(test)]
mod tests;

/// Deterministic small fixture used by conformance and native acceptance. It
/// is test scaffolding, not an ORC generation capability. Production builds
/// never invoke the upstream writer or reader.
#[cfg(any(test, feature = "test-support"))]
pub fn test_fixture_bytes() -> Result<Vec<u8>, String> {
    // Two stripes, four LONG values. Integer RLEv1 literals are used so the
    // file is also consumable by independent ORC readers.
    let mut bytes = b"ORC".to_vec();
    let mut stripes = Vec::new();
    for values in [[1_i64, 2], [3, 4]] {
        let offset = bytes.len() as u64;
        let encoded = [254_u8, (values[0] * 2) as u8, (values[1] * 2) as u8];
        bytes.extend_from_slice(&encoded);
        let footer = proto::StripeFooter {
            streams: vec![proto::Stream {
                kind: Some(proto::stream::Kind::Data as i32),
                column: Some(1),
                length: Some(3),
            }],
            columns: vec![
                proto::ColumnEncoding {
                    kind: Some(0),
                    ..Default::default()
                };
                2
            ],
            ..Default::default()
        }
        .encode_to_vec();
        bytes.extend_from_slice(&footer);
        stripes.push(proto::StripeInformation {
            offset: Some(offset),
            index_length: Some(0),
            data_length: Some(3),
            footer_length: Some(footer.len() as u64),
            number_of_rows: Some(2),
            ..Default::default()
        });
    }
    let footer = proto::Footer {
        header_length: Some(3),
        content_length: Some(bytes.len() as u64),
        stripes,
        types: vec![
            proto::Type {
                kind: Some(proto::r#type::Kind::Struct as i32),
                subtypes: vec![1],
                field_names: vec!["id".into()],
                ..Default::default()
            },
            proto::Type {
                kind: Some(proto::r#type::Kind::Long as i32),
                ..Default::default()
            },
        ],
        number_of_rows: Some(4),
        row_index_stride: Some(0),
        writer: Some(6),
        ..Default::default()
    }
    .encode_to_vec();
    let postscript = proto::PostScript {
        footer_length: Some(footer.len() as u64),
        compression: Some(0),
        compression_block_size: Some(256 * 1024),
        version: vec![0, 12],
        metadata_length: Some(0),
        writer_version: Some(6),
        magic: Some("ORC".into()),
        ..Default::default()
    }
    .encode_to_vec();
    bytes.extend_from_slice(&footer);
    bytes.extend_from_slice(&postscript);
    bytes.push(u8::try_from(postscript.len()).map_err(|_| "Fixture postscript exceeds 255 bytes")?);
    Ok(bytes)
}
