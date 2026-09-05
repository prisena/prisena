//! ORC-native retained Structure behind one staged, source-neutral Module.

pub mod quick_look;

use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;

use async_trait::async_trait;
use base64::Engine as _;
use bytes::Bytes;
use futures::future::BoxFuture;
use orc_rust::ArrowReaderBuilder;
use orc_rust::compression::{
    CodecResource, CodecResourceLimiter, CodecResourceReservation, Compression, Decompressor,
};
use orc_rust::proto::{
    self, BloomFilterIndex, Footer, Metadata, PostScript, RowIndex, StripeFooter,
};
use orc_rust::reader::AsyncChunkReader;
use orc_rust::reader::metadata::{CheckedMetadata, CheckedMetadataLimits};
use prisena_capture::{
    CaptureCheckpoint, CapturePhase, CaptureRuntime, ResourceDelta, RetainedAudit,
};
use prisena_model::{CommandResult, DataTypeFamily, OrcOpenBudget, page_bounds};
use prost::Message;
use serde::Serialize;

#[derive(Clone, Copy, Debug)]
pub struct OrcOpenPolicy {
    pub max_compression_block_size: u64,
    pub max_types: usize,
    pub max_stripes: usize,
    pub max_streams_per_stripe: usize,
    pub max_stored_section_bytes: usize,
    pub max_decoded_section_bytes: usize,
    pub max_protobuf_fields: usize,
    pub max_protobuf_length_bytes: usize,
}

impl Default for OrcOpenPolicy {
    fn default() -> Self {
        Self {
            max_compression_block_size: 128 * 1024 * 1024,
            max_types: 65_536,
            max_stripes: 100_000,
            max_streams_per_stripe: 1_000_000,
            max_stored_section_bytes: 128 * 1024 * 1024,
            max_decoded_section_bytes: 128 * 1024 * 1024,
            max_protobuf_fields: 65_536,
            max_protobuf_length_bytes: 128 * 1024 * 1024,
        }
    }
}

impl OrcOpenPolicy {
    pub fn from_budget(budget: &OrcOpenBudget) -> CommandResult<Self> {
        Ok(Self {
            max_compression_block_size: budget.compression_block_bytes,
            max_types: usize::try_from(budget.types)
                .map_err(|_| "ORC type limit does not fit this platform".to_owned())?,
            max_stripes: usize::try_from(budget.stripes)
                .map_err(|_| "ORC Stripe limit does not fit this platform".to_owned())?,
            max_streams_per_stripe: usize::try_from(budget.streams_per_stripe)
                .map_err(|_| "ORC Stream limit does not fit this platform".to_owned())?,
            max_stored_section_bytes: usize::try_from(budget.stored_section_bytes)
                .map_err(|_| "ORC stored-section limit does not fit this platform".to_owned())?,
            max_decoded_section_bytes: usize::try_from(budget.decoded_section_bytes)
                .map_err(|_| "ORC decoded-section limit does not fit this platform".to_owned())?,
            max_protobuf_fields: usize::try_from(budget.protobuf_fields)
                .map_err(|_| "ORC protobuf-field limit does not fit this platform".to_owned())?,
            max_protobuf_length_bytes: usize::try_from(budget.protobuf_length_bytes)
                .map_err(|_| "ORC protobuf-length limit does not fit this platform".to_owned())?,
        })
    }
}

#[async_trait]
pub trait OrcInput: Send {
    async fn len(&mut self) -> io::Result<u64>;
    async fn is_empty(&mut self) -> io::Result<bool> {
        self.len().await.map(|length| length == 0)
    }
    async fn read_exact(&mut self, offset: u64, length: usize) -> io::Result<Bytes>;
}

pub struct LocalOrcInput {
    file: tokio::fs::File,
}

impl LocalOrcInput {
    pub fn new(file: tokio::fs::File) -> Self {
        Self { file }
    }
}

#[async_trait]
impl OrcInput for LocalOrcInput {
    async fn len(&mut self) -> io::Result<u64> {
        Ok(self.file.metadata().await?.len())
    }

    async fn read_exact(&mut self, offset: u64, length: usize) -> io::Result<Bytes> {
        use tokio::io::{AsyncReadExt, AsyncSeekExt};
        self.file.seek(std::io::SeekFrom::Start(offset)).await?;
        let mut bytes = vec![0_u8; length];
        self.file.read_exact(&mut bytes).await?;
        Ok(bytes.into())
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcOverview {
    pub source_bytes: u64,
    pub rows: u64,
    pub compression: String,
    pub compression_block_size: u64,
    pub type_count: usize,
    pub stripe_count: usize,
    pub stream_count: usize,
    pub row_index_streams: usize,
    pub bloom_streams: usize,
    pub statistic_records: usize,
    pub row_index_coverage_records: usize,
    pub bloom_coverage_records: usize,
    pub normalized_records: usize,
    pub user_metadata_entries: usize,
    pub owned_string_bytes: u64,
    pub format_version: Vec<u32>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcSchemaNode {
    pub column_id: u32,
    pub field_name: Option<String>,
    pub kind: String,
    pub type_family: DataTypeFamily,
    pub children: Vec<u32>,
    pub maximum_length: Option<u32>,
    pub precision: Option<u32>,
    pub scale: Option<u32>,
}

/// The Data Type family of an ORC type, from the proto `Kind` the Footer
/// decoded rather than from the name it prints as `kind` (ADR-0098).
///
/// Matched without a wildcard so a `Kind` the dependency adds is a compile
/// error here rather than a node that silently lands in `Other`.
fn type_family_of(kind: proto::r#type::Kind) -> DataTypeFamily {
    use proto::r#type::Kind;
    match kind {
        Kind::Boolean => DataTypeFamily::Boolean,
        Kind::Byte
        | Kind::Short
        | Kind::Int
        | Kind::Long
        | Kind::Float
        | Kind::Double
        | Kind::Decimal => DataTypeFamily::Number,
        Kind::String | Kind::Varchar | Kind::Char => DataTypeFamily::Text,
        Kind::Binary => DataTypeFamily::Binary,
        Kind::Timestamp | Kind::TimestampInstant | Kind::Date => DataTypeFamily::Temporal,
        Kind::List | Kind::Map | Kind::Struct | Kind::Union => DataTypeFamily::Nested,
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcStripeEvidence {
    pub stripe_reference: String,
    pub ordinal: usize,
    pub offset: u64,
    pub index_bytes: u64,
    pub data_bytes: u64,
    pub footer_bytes: u64,
    pub rows: u64,
    pub column_count: usize,
    pub stream_count: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcColumnEvidence {
    pub column_reference: String,
    pub stripe_ordinal: usize,
    pub column_id: u32,
    pub encoding: String,
    pub dictionary_size: Option<u32>,
    pub bloom_encoding: Option<u32>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcStreamEvidence {
    pub stream_reference: String,
    pub stripe_ordinal: usize,
    pub stream_ordinal: usize,
    pub column_id: u32,
    pub kind: String,
    pub offset: u64,
    pub length: u64,
    pub section: &'static str,
    pub retained_entry_count: Option<usize>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcStructure {
    pub overview: OrcOverview,
    pub schema: Vec<OrcSchemaNode>,
    pub stripes: Vec<OrcStripeEvidence>,
    pub columns: Vec<OrcColumnEvidence>,
    pub streams: Vec<OrcStreamEvidence>,
}

/// The byte extents of the file's own metadata sections, as Open measured them
/// while it read them.
///
/// These are the trailer's own lengths rather than a reading of the arena, so
/// they are retained beside the Structure instead of being recomputed: a
/// projection that has to state what the Postscript, the Footer or the
/// stripe-statistics Metadata weigh may not go back to the source for it
/// (ADR-0087). They are deliberately not part of `OrcOverview`, which is
/// published evidence with its own contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OrcMetadataExtents {
    /// The Postscript message's own stored length, excluding the single
    /// trailing byte that declares it.
    pub postscript_bytes: u64,
    pub footer_bytes: u64,
    /// The stripe-statistics Metadata section; zero when the writer wrote none.
    pub metadata_bytes: u64,
}

#[derive(Clone)]
pub struct OrcSubject {
    checked_metadata: CheckedMetadata,
    structure: Arc<OrcStructure>,
    metadata_extents: OrcMetadataExtents,
    retained_bytes: u64,
    compression: Option<Compression>,
}

impl OrcSubject {
    pub fn overview(&self) -> &OrcOverview {
        &self.structure.overview
    }

    pub fn metadata_extents(&self) -> OrcMetadataExtents {
        self.metadata_extents
    }

    pub fn schema_page(&self, offset: usize, limit: usize) -> OrcPage<OrcSchemaNode> {
        page(&self.structure.schema, offset, limit)
    }

    pub fn stripes_page(&self, offset: usize, limit: usize) -> OrcPage<OrcStripeEvidence> {
        page(&self.structure.stripes, offset, limit)
    }

    pub fn columns_page(
        &self,
        stripe_ordinal: usize,
        offset: usize,
        limit: usize,
    ) -> OrcPage<OrcColumnEvidence> {
        let items = self
            .structure
            .columns
            .iter()
            .filter(|column| column.stripe_ordinal == stripe_ordinal)
            .cloned()
            .collect::<Vec<_>>();
        page(&items, offset, limit)
    }

    pub fn streams_page(
        &self,
        stripe_ordinal: usize,
        column_id: Option<u32>,
        offset: usize,
        limit: usize,
    ) -> OrcPage<OrcStreamEvidence> {
        let items = self
            .structure
            .streams
            .iter()
            .filter(|stream| {
                stream.stripe_ordinal == stripe_ordinal
                    && column_id.is_none_or(|column| stream.column_id == column)
            })
            .cloned()
            .collect::<Vec<_>>();
        page(&items, offset, limit)
    }

    pub fn structure(&self) -> &OrcStructure {
        &self.structure
    }

    /// Conservative native-allocation upper bound admitted at Open. This
    /// includes the normalized arena and the private checked-reader handoff;
    /// it deliberately does not use serialized JSON size as an allocation
    /// proxy.
    pub fn retained_bytes(&self) -> u64 {
        self.retained_bytes
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcPage<T> {
    pub offset: usize,
    pub limit: usize,
    pub total: usize,
    pub items: Vec<T>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcRowIndexEntryEvidence {
    pub ordinal: usize,
    pub positions: Vec<u64>,
    pub value_count: Option<u64>,
    pub has_null: Option<bool>,
    pub bytes_on_disk: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcBloomEntryEvidence {
    pub ordinal: usize,
    pub hash_functions: Option<u32>,
    pub bitset_words: usize,
    pub utf8_bitset_bytes: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OrcStorageEntryKind {
    UncompressedExtent,
    OriginalChunk,
    CompressedChunk,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcStorageEntry {
    pub ordinal: usize,
    pub kind: OrcStorageEntryKind,
    pub stream_relative_offset: u64,
    pub file_offset: u64,
    pub header_bytes: u64,
    pub payload_bytes: u64,
    pub stored_bytes: u64,
    pub decoded_bytes: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcStreamDetail {
    pub stream: OrcStreamEvidence,
    pub stored_sample_base64: String,
    pub sampled_bytes: usize,
    pub sample_truncated: bool,
    pub storage_entries: OrcPage<OrcStorageEntry>,
    pub row_index_entries: OrcPage<OrcRowIndexEntryEvidence>,
    pub bloom_entries: OrcPage<OrcBloomEntryEvidence>,
    pub warnings: Vec<String>,
}

fn page<T: Clone>(items: &[T], offset: usize, limit: usize) -> OrcPage<T> {
    let (start, end, effective_limit) = page_bounds(items.len(), offset, limit);
    OrcPage {
        offset: start,
        limit: effective_limit,
        total: items.len(),
        items: items[start..end].to_vec(),
    }
}

pub struct StagedOrcOpen {
    pub subject: OrcSubject,
    pub retained_audit: RetainedAudit,
}

struct CaptureCodecLimiter {
    runtime: CaptureRuntime,
}

impl CodecResourceLimiter for CaptureCodecLimiter {
    fn reserve(
        &self,
        _resource: CodecResource,
        bytes: usize,
    ) -> std::result::Result<Box<dyn CodecResourceReservation>, String> {
        let bytes = u64::try_from(bytes).map_err(|_| "codec reservation overflow".to_owned())?;
        let reservation = self
            .runtime
            .reserve(ResourceDelta::default().working_bytes(bytes))
            .map_err(|error| error.to_string())?;
        Ok(Box::new(reservation))
    }
}

pub async fn stage_orc_open<I: OrcInput>(
    mut input: I,
    arena_id: &str,
    policy: OrcOpenPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<StagedOrcOpen> {
    validate_policy(policy)?;
    let source_len = input.len().await.map_err(|error| error.to_string())?;
    if source_len < 4 {
        return Err("ORC source is too short".to_owned());
    }
    let header = read_section(&mut input, 0, 3, policy, runtime).await?;
    if header.as_ref() != b"ORC" {
        return Err("ORC header magic is missing".to_owned());
    }
    let ps_len =
        usize::from(read_section(&mut input, source_len - 1, 1, policy, runtime).await?[0]);
    let ps_start = source_len
        .checked_sub(1)
        .and_then(|value| value.checked_sub(u64::try_from(ps_len).ok()?))
        .ok_or_else(|| "ORC Postscript length underflows the source".to_owned())?;
    let postscript = decode_message::<PostScript>(
        read_section(&mut input, ps_start, ps_len, policy, runtime).await?,
        policy,
        runtime,
    )?;
    let raw_compression = postscript.compression.unwrap_or_default();
    let compression = Compression::try_from_raw(
        raw_compression,
        postscript.compression_block_size,
        policy.max_compression_block_size,
    )
    .map_err(|error| error.to_string())?;
    let footer_len = postscript
        .footer_length
        .ok_or_else(|| "ORC Footer length is missing".to_owned())?;
    let metadata_len = postscript.metadata_length.unwrap_or_default();
    let encrypted_len = postscript.stripe_statistics_length.unwrap_or_default();
    if encrypted_len != 0 {
        return Err("Encrypted ORC stripe statistics are not supported".to_owned());
    }
    let footer_start = ps_start
        .checked_sub(footer_len)
        .ok_or_else(|| "ORC Footer range underflows the source".to_owned())?;
    let metadata_start = footer_start
        .checked_sub(metadata_len)
        .ok_or_else(|| "ORC Metadata range underflows the source".to_owned())?;
    let limiter: Arc<dyn CodecResourceLimiter> = Arc::new(CaptureCodecLimiter {
        runtime: runtime.clone(),
    });
    let footer = decode_section::<Footer>(
        read_section_u64(&mut input, footer_start, footer_len, policy, runtime).await?,
        compression,
        policy,
        runtime,
        Arc::clone(&limiter),
    )?;
    let metadata = if metadata_len == 0 {
        Metadata::default()
    } else {
        decode_section::<Metadata>(
            read_section_u64(&mut input, metadata_start, metadata_len, policy, runtime).await?,
            compression,
            policy,
            runtime,
            Arc::clone(&limiter),
        )?
    };
    if footer.types.len() > policy.max_types || footer.stripes.len() > policy.max_stripes {
        return Err("ORC retained Structure count exceeds Open policy".to_owned());
    }
    let names = schema_names(&footer);
    let schema = footer
        .types
        .iter()
        .enumerate()
        .map(|(column, value)| {
            let kind = value
                .kind
                .and_then(|raw| proto::r#type::Kind::try_from(raw).ok())
                .ok_or_else(|| "ORC type kind is missing or unknown".to_owned())?;
            Ok(OrcSchemaNode {
                column_id: u32::try_from(column).map_err(|_| "ORC column overflow".to_owned())?,
                field_name: names
                    .get(&(u32::try_from(column).unwrap_or(u32::MAX)))
                    .cloned(),
                kind: kind.as_str_name().to_owned(),
                type_family: type_family_of(kind),
                children: value.subtypes.clone(),
                maximum_length: value.maximum_length,
                precision: value.precision,
                scale: value.scale,
            })
        })
        .collect::<CommandResult<Vec<_>>>()?;
    let mut checked_footers = Vec::with_capacity(footer.stripes.len());
    let mut stripes = Vec::with_capacity(footer.stripes.len());
    let mut columns = Vec::new();
    let mut streams = Vec::new();
    let mut row_index_streams = 0_usize;
    let mut bloom_streams = 0_usize;
    for (stripe_ordinal, stripe) in footer.stripes.iter().enumerate() {
        let offset = required(stripe.offset, "Stripe offset")?;
        let index_bytes = required(stripe.index_length, "Stripe index length")?;
        let data_bytes = required(stripe.data_length, "Stripe data length")?;
        let footer_bytes = required(stripe.footer_length, "Stripe Footer length")?;
        let rows = required(stripe.number_of_rows, "Stripe row count")?;
        let stripe_footer_offset = offset
            .checked_add(index_bytes)
            .and_then(|value| value.checked_add(data_bytes))
            .ok_or_else(|| "ORC Stripe extent overflow".to_owned())?;
        let stripe_footer = decode_section::<StripeFooter>(
            read_section_u64(
                &mut input,
                stripe_footer_offset,
                footer_bytes,
                policy,
                runtime,
            )
            .await?,
            compression,
            policy,
            runtime,
            Arc::clone(&limiter),
        )?;
        if stripe_footer.streams.len() > policy.max_streams_per_stripe {
            return Err("ORC Stream count exceeds Open policy".to_owned());
        }
        for (column_id, encoding) in stripe_footer.columns.iter().enumerate() {
            let kind = encoding
                .kind
                .and_then(|raw| proto::column_encoding::Kind::try_from(raw).ok())
                .ok_or_else(|| "ORC Column encoding is missing or unknown".to_owned())?;
            columns.push(OrcColumnEvidence {
                column_reference: format!("{arena_id}:stripe:{stripe_ordinal}:column:{column_id}"),
                stripe_ordinal,
                column_id: u32::try_from(column_id)
                    .map_err(|_| "ORC column ordinal overflow".to_owned())?,
                encoding: kind.as_str_name().to_owned(),
                dictionary_size: encoding.dictionary_size,
                bloom_encoding: encoding.bloom_encoding,
            });
        }
        let index_end = offset
            .checked_add(index_bytes)
            .ok_or_else(|| "ORC index extent overflow".to_owned())?;
        let data_end = index_end
            .checked_add(data_bytes)
            .ok_or_else(|| "ORC data extent overflow".to_owned())?;
        let mut stream_offset = offset;
        for (stream_ordinal, stream) in stripe_footer.streams.iter().enumerate() {
            let raw_kind = stream
                .kind
                .ok_or_else(|| "ORC Stream kind is missing".to_owned())?;
            let kind = proto::stream::Kind::try_from(raw_kind)
                .map_err(|_| "ORC Stream kind is unknown".to_owned())?;
            let column_id = stream
                .column
                .ok_or_else(|| "ORC Stream column is missing".to_owned())?;
            let length = stream
                .length
                .ok_or_else(|| "ORC Stream length is missing".to_owned())?;
            let end = stream_offset
                .checked_add(length)
                .ok_or_else(|| "ORC Stream extent overflow".to_owned())?;
            let section = if end <= index_end {
                "index"
            } else if stream_offset >= index_end && end <= data_end {
                "data"
            } else {
                return Err("ORC Stream crosses index/data section boundary".to_owned());
            };
            let retained_entry_count = match kind {
                proto::stream::Kind::RowIndex => {
                    row_index_streams += 1;
                    None
                }
                proto::stream::Kind::BloomFilter | proto::stream::Kind::BloomFilterUtf8 => {
                    bloom_streams += 1;
                    None
                }
                _ => None,
            };
            streams.push(OrcStreamEvidence {
                stream_reference: format!(
                    "{arena_id}:stripe:{stripe_ordinal}:stream:{stream_ordinal}"
                ),
                stripe_ordinal,
                stream_ordinal,
                column_id,
                kind: kind.as_str_name().to_owned(),
                offset: stream_offset,
                length,
                section,
                retained_entry_count,
            });
            stream_offset = end;
        }
        if stream_offset != data_end {
            return Err("ORC Stream lengths do not cover Stripe index/data bytes".to_owned());
        }
        stripes.push(OrcStripeEvidence {
            stripe_reference: format!("{arena_id}:stripe:{stripe_ordinal}"),
            ordinal: stripe_ordinal,
            offset,
            index_bytes,
            data_bytes,
            footer_bytes,
            rows,
            column_count: stripe_footer.columns.len(),
            stream_count: stripe_footer.streams.len(),
        });
        checked_footers.push(stripe_footer);
    }
    let statistic_records = footer
        .statistics
        .len()
        .checked_add(
            metadata
                .stripe_stats
                .iter()
                .try_fold(0_usize, |total, stripe| {
                    total.checked_add(stripe.col_stats.len())
                })
                .ok_or_else(|| "ORC statistic record count overflow".to_owned())?,
        )
        .ok_or_else(|| "ORC statistic record count overflow".to_owned())?;
    let normalized_records = 1_usize
        .checked_add(schema.len())
        .and_then(|total| total.checked_add(stripes.len()))
        .and_then(|total| total.checked_add(streams.len()))
        .and_then(|total| total.checked_add(columns.len()))
        .and_then(|total| total.checked_add(statistic_records))
        .and_then(|total| total.checked_add(row_index_streams))
        .and_then(|total| total.checked_add(bloom_streams))
        .ok_or_else(|| "ORC normalized record count overflow".to_owned())?;
    let checked_handoff_upper = checked_metadata_upper_bound(&footer, &metadata, &checked_footers)?;
    let checked_metadata = CheckedMetadata::try_new_with_limits(
        source_len,
        postscript.clone(),
        footer.clone(),
        metadata,
        checked_footers,
        CheckedMetadataLimits {
            max_compression_block_size: policy.max_compression_block_size,
            max_types: policy.max_types,
            max_stripes: policy.max_stripes,
            max_streams_per_stripe: policy.max_streams_per_stripe,
        },
    )
    .map_err(|error| error.to_string())?;
    let user_metadata_entries = footer.metadata.len();
    let user_metadata_string_bytes = footer
        .metadata
        .iter()
        .try_fold(0_u64, |total, entry| {
            total.checked_add(u64::try_from(entry.name.as_ref().map_or(0, String::len)).ok()?)
        })
        .ok_or_else(|| "ORC user-metadata string accounting overflow".to_owned())?;
    let mut structure = OrcStructure {
        overview: OrcOverview {
            source_bytes: source_len,
            rows: footer.number_of_rows.unwrap_or_default(),
            compression: proto::CompressionKind::try_from(raw_compression)
                .map_err(|_| "ORC compression kind is unknown".to_owned())?
                .as_str_name()
                .to_owned(),
            compression_block_size: postscript.compression_block_size.unwrap_or(256 * 1024),
            type_count: footer.types.len(),
            stripe_count: stripes.len(),
            stream_count: streams.len(),
            row_index_streams,
            bloom_streams,
            statistic_records,
            row_index_coverage_records: row_index_streams,
            bloom_coverage_records: bloom_streams,
            normalized_records,
            user_metadata_entries,
            owned_string_bytes: 0,
            format_version: postscript.version,
        },
        schema,
        stripes,
        columns,
        streams,
    };
    structure.overview.owned_string_bytes = structure_owned_string_bytes(&structure)?
        .checked_add(user_metadata_string_bytes)
        .ok_or_else(|| "ORC owned-string accounting overflow".to_owned())?;
    let retained_bytes = structure_retained_bytes(&structure)?
        .checked_add(checked_handoff_upper)
        .ok_or_else(|| "ORC retained audit overflow".to_owned())?;
    Ok(StagedOrcOpen {
        subject: OrcSubject {
            checked_metadata,
            structure: Arc::new(structure),
            metadata_extents: OrcMetadataExtents {
                postscript_bytes: u64::try_from(ps_len)
                    .map_err(|_| "ORC Postscript length does not fit u64".to_owned())?,
                footer_bytes: footer_len,
                metadata_bytes: metadata_len,
            },
            retained_bytes,
            compression,
        },
        retained_audit: RetainedAudit {
            retained_bytes,
            witnessed_subjects: 1,
            provider_paths: 0,
            opaque_handles: 0,
        },
    })
}

fn structure_owned_string_bytes(structure: &OrcStructure) -> CommandResult<u64> {
    let mut lengths = std::iter::once(structure.overview.compression.len())
        .chain(structure.schema.iter().flat_map(|node| {
            [
                node.field_name.as_ref().map_or(0, String::len),
                node.kind.len(),
            ]
        }))
        .chain(
            structure
                .stripes
                .iter()
                .map(|stripe| stripe.stripe_reference.len()),
        )
        .chain(
            structure
                .columns
                .iter()
                .flat_map(|column| [column.column_reference.len(), column.encoding.len()]),
        )
        .chain(structure.streams.iter().flat_map(|stream| {
            [
                stream.stream_reference.len(),
                stream.kind.len(),
                stream.section.len(),
            ]
        }));
    lengths
        .try_fold(0_u64, |total, length| {
            total.checked_add(u64::try_from(length).ok()?)
        })
        .ok_or_else(|| "ORC owned-string accounting overflow".to_owned())
}

/// Explicit Physical Artifact Detail for one retained Stream identity. Open
/// retains only coverage; this operation rereads exactly the selected Stream,
/// decodes only index/Bloom families, and returns no complete Bloom bitset.
pub struct OrcStreamDetailRequest {
    pub stripe_ordinal: usize,
    pub stream_ordinal: usize,
    pub offset: usize,
    pub limit: usize,
}

pub async fn introspect_orc_stream<I: OrcInput>(
    subject: &OrcSubject,
    mut input: I,
    request: OrcStreamDetailRequest,
    policy: OrcOpenPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<OrcStreamDetail> {
    let stream = subject
        .structure
        .streams
        .iter()
        .find(|stream| {
            stream.stripe_ordinal == request.stripe_ordinal
                && stream.stream_ordinal == request.stream_ordinal
        })
        .cloned()
        .ok_or_else(|| "That ORC Stream identity is not retained by this Session".to_owned())?;
    let stored =
        read_section_u64(&mut input, stream.offset, stream.length, policy, runtime).await?;
    let sample_len = stored.len().min(64);
    let stored_sample_base64 =
        base64::engine::general_purpose::STANDARD.encode(&stored[..sample_len]);
    let storage_entries = storage_entries_page(
        &stored,
        &stream,
        subject.compression.is_some(),
        request.offset,
        request.limit,
        runtime,
    )?;
    let mut row_index_entries = Vec::new();
    let mut bloom_entries = Vec::new();
    match stream.kind.as_str() {
        "ROW_INDEX" => {
            let decoded = decode_section::<RowIndex>(
                stored.clone(),
                subject.compression,
                policy,
                runtime,
                Arc::new(CaptureCodecLimiter {
                    runtime: runtime.clone(),
                }),
            )?;
            row_index_entries = decoded
                .entry
                .into_iter()
                .enumerate()
                .map(|(ordinal, entry)| OrcRowIndexEntryEvidence {
                    ordinal,
                    positions: entry.positions,
                    value_count: entry
                        .statistics
                        .as_ref()
                        .and_then(|value| value.number_of_values),
                    has_null: entry.statistics.as_ref().and_then(|value| value.has_null),
                    bytes_on_disk: entry
                        .statistics
                        .as_ref()
                        .and_then(|value| value.bytes_on_disk),
                })
                .collect();
        }
        "BLOOM_FILTER" | "BLOOM_FILTER_UTF8" => {
            let decoded = decode_section::<BloomFilterIndex>(
                stored.clone(),
                subject.compression,
                policy,
                runtime,
                Arc::new(CaptureCodecLimiter {
                    runtime: runtime.clone(),
                }),
            )?;
            bloom_entries = decoded
                .bloom_filter
                .into_iter()
                .enumerate()
                .map(|(ordinal, entry)| OrcBloomEntryEvidence {
                    ordinal,
                    hash_functions: entry.num_hash_functions,
                    bitset_words: entry.bitset.len(),
                    utf8_bitset_bytes: entry.utf8bitset.as_ref().map_or(0, Vec::len),
                })
                .collect();
        }
        _ => {}
    }
    Ok(OrcStreamDetail {
        stream,
        stored_sample_base64,
        sampled_bytes: sample_len,
        sample_truncated: stored.len() > sample_len,
        storage_entries,
        row_index_entries: page(&row_index_entries, request.offset, request.limit),
        bloom_entries: page(&bloom_entries, request.offset, request.limit),
        warnings: Vec::new(),
    })
}

fn storage_entries_page(
    stored: &[u8],
    stream: &OrcStreamEvidence,
    is_compressed: bool,
    requested_offset: usize,
    requested_limit: usize,
    runtime: &CaptureRuntime,
) -> CommandResult<OrcPage<OrcStorageEntry>> {
    let stored_bytes =
        u64::try_from(stored.len()).map_err(|_| "ORC Stream extent does not fit u64".to_owned())?;
    if stored_bytes != stream.length {
        return Err("ORC Stream read did not match its retained extent".to_owned());
    }
    stream
        .offset
        .checked_add(stream.length)
        .ok_or_else(|| "ORC Stream extent end overflow".to_owned())?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::FinalValidation,
            completed_units: 0,
            total_units: Some(stored_bytes),
        })
        .map_err(|error| error.to_string())?;

    let (_, _, effective_limit) = page_bounds(0, 0, requested_limit);
    let mut items = Vec::with_capacity(effective_limit);
    if !is_compressed {
        if requested_offset == 0 && effective_limit > 0 {
            items.push(OrcStorageEntry {
                ordinal: 0,
                kind: OrcStorageEntryKind::UncompressedExtent,
                stream_relative_offset: 0,
                file_offset: stream.offset,
                header_bytes: 0,
                payload_bytes: stored_bytes,
                stored_bytes,
                decoded_bytes: Some(stored_bytes),
            });
        }
        runtime
            .checkpoint(CaptureCheckpoint {
                phase: CapturePhase::FinalValidation,
                completed_units: stored_bytes,
                total_units: Some(stored_bytes),
            })
            .map_err(|error| error.to_string())?;
        return Ok(OrcPage {
            offset: requested_offset.min(1),
            limit: effective_limit,
            total: 1,
            items,
        });
    }

    const CHUNK_HEADER_BYTES: usize = 3;
    let mut cursor = 0_usize;
    let mut ordinal = 0_usize;
    while cursor < stored.len() {
        let header_end = cursor
            .checked_add(CHUNK_HEADER_BYTES)
            .ok_or_else(|| "ORC compression chunk header offset overflow".to_owned())?;
        let header = stored
            .get(cursor..header_end)
            .ok_or_else(|| "ORC compression chunk header is truncated".to_owned())?;
        let length_and_flag =
            u32::from(header[0]) | (u32::from(header[1]) << 8) | (u32::from(header[2]) << 16);
        let is_original = length_and_flag & 1 == 1;
        let payload_bytes = usize::try_from(length_and_flag >> 1)
            .map_err(|_| "ORC compression chunk payload length overflow".to_owned())?;
        let payload_end = header_end
            .checked_add(payload_bytes)
            .ok_or_else(|| "ORC compression chunk payload end overflow".to_owned())?;
        if payload_end > stored.len() {
            return Err("ORC compression chunk payload exceeds the Stream extent".to_owned());
        }

        let stream_relative_offset = u64::try_from(cursor)
            .map_err(|_| "ORC compression chunk offset does not fit u64".to_owned())?;
        let file_offset = stream
            .offset
            .checked_add(stream_relative_offset)
            .ok_or_else(|| "ORC compression chunk file offset overflow".to_owned())?;
        let payload_bytes = u64::try_from(payload_bytes)
            .map_err(|_| "ORC compression chunk payload does not fit u64".to_owned())?;
        let header_bytes = u64::try_from(CHUNK_HEADER_BYTES)
            .map_err(|_| "ORC compression chunk header size does not fit u64".to_owned())?;
        let chunk_stored_bytes = header_bytes
            .checked_add(payload_bytes)
            .ok_or_else(|| "ORC compression chunk stored size overflow".to_owned())?;

        if ordinal >= requested_offset && items.len() < effective_limit {
            items.push(OrcStorageEntry {
                ordinal,
                kind: if is_original {
                    OrcStorageEntryKind::OriginalChunk
                } else {
                    OrcStorageEntryKind::CompressedChunk
                },
                stream_relative_offset,
                file_offset,
                header_bytes,
                payload_bytes,
                stored_bytes: chunk_stored_bytes,
                decoded_bytes: is_original.then_some(payload_bytes),
            });
        }

        cursor = payload_end;
        ordinal = ordinal
            .checked_add(1)
            .ok_or_else(|| "ORC compression chunk count overflow".to_owned())?;
        if ordinal.is_multiple_of(4096) {
            runtime
                .checkpoint(CaptureCheckpoint {
                    phase: CapturePhase::FinalValidation,
                    completed_units: u64::try_from(cursor)
                        .map_err(|_| "ORC compression scan offset does not fit u64".to_owned())?,
                    total_units: Some(stored_bytes),
                })
                .map_err(|error| error.to_string())?;
        }
    }
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::FinalValidation,
            completed_units: stored_bytes,
            total_units: Some(stored_bytes),
        })
        .map_err(|error| error.to_string())?;

    Ok(OrcPage {
        offset: requested_offset.min(ordinal),
        limit: effective_limit,
        total: ordinal,
        items,
    })
}

fn validate_policy(policy: OrcOpenPolicy) -> CommandResult<()> {
    if policy.max_compression_block_size == 0
        || policy.max_types == 0
        || policy.max_stripes == 0
        || policy.max_streams_per_stripe == 0
        || policy.max_stored_section_bytes == 0
        || policy.max_decoded_section_bytes == 0
        || policy.max_protobuf_fields == 0
        || policy.max_protobuf_length_bytes == 0
    {
        return Err("ORC Open policy limits must be positive".to_owned());
    }
    Ok(())
}

fn required(value: Option<u64>, label: &str) -> CommandResult<u64> {
    value.ok_or_else(|| format!("{label} is missing"))
}

async fn read_section<I: OrcInput>(
    input: &mut I,
    offset: u64,
    length: usize,
    policy: OrcOpenPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<Bytes> {
    if length > policy.max_stored_section_bytes {
        return Err("ORC stored section exceeds Open policy".to_owned());
    }
    runtime
        .charge_metadata_source_read(
            u64::try_from(length).map_err(|_| "ORC read length overflow".to_owned())?,
        )
        .map_err(|error| error.to_string())?;
    input
        .read_exact(offset, length)
        .await
        .map_err(|error| error.to_string())
}

async fn read_section_u64<I: OrcInput>(
    input: &mut I,
    offset: u64,
    length: u64,
    policy: OrcOpenPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<Bytes> {
    read_section(
        input,
        offset,
        usize::try_from(length).map_err(|_| "ORC section length overflow".to_owned())?,
        policy,
        runtime,
    )
    .await
}

fn decode_section<M: Message + Default>(
    stored: Bytes,
    compression: Option<Compression>,
    policy: OrcOpenPolicy,
    runtime: &CaptureRuntime,
    limiter: Arc<dyn CodecResourceLimiter>,
) -> CommandResult<M> {
    let working = runtime
        .reserve(
            ResourceDelta::default().working_bytes(
                u64::try_from(policy.max_decoded_section_bytes)
                    .map_err(|_| "ORC decoded section limit overflow".to_owned())?,
            ),
        )
        .map_err(|error| error.to_string())?;
    let mut decoded = Vec::new();
    std::io::Read::read_to_end(
        &mut Decompressor::new_with_resource_limiter(stored, compression, Vec::new(), limiter),
        &mut decoded,
    )
    .map_err(|error| error.to_string())?;
    if decoded.len() > policy.max_decoded_section_bytes {
        return Err("ORC decoded section exceeds Open policy".to_owned());
    }
    let message = decode_message::<M>(decoded.into(), policy, runtime)?;
    drop(working);
    Ok(message)
}

fn structure_retained_bytes(structure: &OrcStructure) -> CommandResult<u64> {
    let mut bytes = std::mem::size_of::<OrcStructure>()
        .checked_add(structure.schema.capacity() * std::mem::size_of::<OrcSchemaNode>())
        .and_then(|value| {
            value.checked_add(
                structure.stripes.capacity() * std::mem::size_of::<OrcStripeEvidence>(),
            )
        })
        .and_then(|value| {
            value.checked_add(
                structure.columns.capacity() * std::mem::size_of::<OrcColumnEvidence>(),
            )
        })
        .and_then(|value| {
            value.checked_add(
                structure.streams.capacity() * std::mem::size_of::<OrcStreamEvidence>(),
            )
        })
        .ok_or_else(|| "ORC retained arena size overflow".to_owned())?;
    bytes = bytes
        .checked_add(structure.overview.compression.capacity())
        .and_then(|value| {
            value.checked_add(
                structure.overview.format_version.capacity() * std::mem::size_of::<u32>(),
            )
        })
        .ok_or_else(|| "ORC retained overview size overflow".to_owned())?;
    for node in &structure.schema {
        bytes = bytes
            .checked_add(node.field_name.as_ref().map_or(0, String::capacity))
            .and_then(|value| value.checked_add(node.kind.capacity()))
            .and_then(|value| {
                value.checked_add(node.children.capacity() * std::mem::size_of::<u32>())
            })
            .ok_or_else(|| "ORC retained schema size overflow".to_owned())?;
    }
    for stripe in &structure.stripes {
        bytes = bytes
            .checked_add(stripe.stripe_reference.capacity())
            .ok_or_else(|| "ORC retained Stripe size overflow".to_owned())?;
    }
    for column in &structure.columns {
        bytes = bytes
            .checked_add(column.column_reference.capacity())
            .and_then(|value| value.checked_add(column.encoding.capacity()))
            .ok_or_else(|| "ORC retained Column size overflow".to_owned())?;
    }
    for stream in &structure.streams {
        bytes = bytes
            .checked_add(stream.stream_reference.capacity())
            .and_then(|value| value.checked_add(stream.kind.capacity()))
            .ok_or_else(|| "ORC retained Stream size overflow".to_owned())?;
    }
    u64::try_from(bytes).map_err(|_| "ORC retained arena does not fit u64".to_owned())
}

/// The fork's checked token intentionally hides its representation. Until it
/// exposes an allocation audit, reserve a documented conservative upper bound
/// from the exact protobuf population: eight bytes per encoded byte plus the
/// outer native nodes. This is admission-safe and never claims to be a JSON or
/// wire-size measurement.
fn checked_metadata_upper_bound(
    footer: &Footer,
    metadata: &Metadata,
    stripe_footers: &[StripeFooter],
) -> CommandResult<u64> {
    let encoded = footer
        .encoded_len()
        .checked_add(metadata.encoded_len())
        .and_then(|value| {
            stripe_footers
                .iter()
                .try_fold(value, |sum, footer| sum.checked_add(footer.encoded_len()))
        })
        .ok_or_else(|| "ORC checked metadata size overflow".to_owned())?;
    let native_nodes = std::mem::size_of::<CheckedMetadata>()
        .checked_add(std::mem::size_of::<Footer>())
        .and_then(|value| value.checked_add(std::mem::size_of::<Metadata>()))
        .and_then(|value| value.checked_add(std::mem::size_of_val(stripe_footers)))
        .ok_or_else(|| "ORC checked metadata node size overflow".to_owned())?;
    let upper = encoded
        .checked_mul(8)
        .and_then(|value| value.checked_add(native_nodes))
        .ok_or_else(|| "ORC checked metadata upper bound overflow".to_owned())?;
    u64::try_from(upper).map_err(|_| "ORC checked metadata upper bound does not fit u64".to_owned())
}

fn decode_message<M: Message + Default>(
    bytes: Bytes,
    policy: OrcOpenPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<M> {
    let scan = scan_wire(&bytes, policy)?;
    let upper = bytes
        .len()
        .checked_mul(8)
        .and_then(|value| value.checked_add(scan.fields.saturating_mul(64)))
        .and_then(|value| value.checked_add(scan.length_bytes))
        .ok_or_else(|| "ORC protobuf reservation overflow".to_owned())?;
    let reservation = runtime
        .reserve(ResourceDelta::default().working_bytes(
            u64::try_from(upper).map_err(|_| "ORC protobuf upper overflow".to_owned())?,
        ))
        .map_err(|error| error.to_string())?;
    let decoded = M::decode(bytes).map_err(|error| error.to_string())?;
    drop(reservation);
    Ok(decoded)
}

struct WireScan {
    fields: usize,
    length_bytes: usize,
}

fn scan_wire(bytes: &[u8], policy: OrcOpenPolicy) -> CommandResult<WireScan> {
    let mut position = 0_usize;
    let mut fields = 0_usize;
    let mut length_bytes = 0_usize;
    while position < bytes.len() {
        let key = varint(bytes, &mut position)?;
        if key >> 3 == 0 {
            return Err("ORC protobuf field zero is invalid".to_owned());
        }
        fields += 1;
        if fields > policy.max_protobuf_fields {
            return Err("ORC protobuf field count exceeds Open policy".to_owned());
        }
        match key & 7 {
            0 => {
                varint(bytes, &mut position)?;
            }
            1 => position = position.checked_add(8).ok_or("ORC fixed64 overflow")?,
            2 => {
                let length = usize::try_from(varint(bytes, &mut position)?)
                    .map_err(|_| "ORC protobuf length overflow".to_owned())?;
                if length > policy.max_protobuf_length_bytes {
                    return Err("ORC protobuf length exceeds Open policy".to_owned());
                }
                position = position
                    .checked_add(length)
                    .ok_or_else(|| "ORC protobuf extent overflow".to_owned())?;
                length_bytes = length_bytes
                    .checked_add(length)
                    .ok_or_else(|| "ORC protobuf length sum overflow".to_owned())?;
            }
            5 => position = position.checked_add(4).ok_or("ORC fixed32 overflow")?,
            _ => return Err("ORC protobuf wire type is unsupported".to_owned()),
        }
        if position > bytes.len() {
            return Err("ORC protobuf field exceeds payload".to_owned());
        }
    }
    Ok(WireScan {
        fields,
        length_bytes,
    })
}

fn varint(bytes: &[u8], position: &mut usize) -> CommandResult<u64> {
    let mut value = 0_u64;
    for shift in (0..70).step_by(7) {
        let byte = *bytes
            .get(*position)
            .ok_or_else(|| "ORC protobuf varint is truncated".to_owned())?;
        *position += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err("ORC protobuf varint is overlong".to_owned())
}

fn schema_names(footer: &Footer) -> BTreeMap<u32, String> {
    let mut names = BTreeMap::new();
    for parent in &footer.types {
        for (index, child) in parent.subtypes.iter().enumerate() {
            if let Some(name) = parent.field_names.get(index) {
                names.entry(*child).or_insert_with(|| name.clone());
            }
        }
    }
    names
}

pub struct OrcAsyncReader<I> {
    inner: I,
}

impl<I> OrcAsyncReader<I> {
    pub fn new(inner: I) -> Self {
        Self { inner }
    }
}

impl<I: OrcInput> AsyncChunkReader for OrcAsyncReader<I> {
    fn len(&mut self) -> BoxFuture<'_, io::Result<u64>> {
        Box::pin(self.inner.len())
    }

    fn get_bytes(&mut self, offset: u64, length: u64) -> BoxFuture<'_, io::Result<Bytes>> {
        Box::pin(async move {
            self.inner
                .read_exact(
                    offset,
                    usize::try_from(length).map_err(|_| {
                        io::Error::new(io::ErrorKind::InvalidInput, "ORC range length overflow")
                    })?,
                )
                .await
        })
    }
}

pub async fn checked_arrow_reader<I: OrcInput + 'static>(
    subject: &OrcSubject,
    input: I,
    runtime: CaptureRuntime,
) -> CommandResult<orc_rust::async_arrow_reader::ArrowStreamReader<OrcAsyncReader<I>>> {
    let limiter: Arc<dyn CodecResourceLimiter> = Arc::new(CaptureCodecLimiter { runtime });
    ArrowReaderBuilder::try_new_async_with_checked_metadata(
        OrcAsyncReader::new(input),
        subject.checked_metadata.clone(),
        limiter,
    )
    .await
    .map(ArrowReaderBuilder::build_async)
    .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_capture::CaptureLimits;
    use std::sync::Mutex;

    struct RecordingInput {
        inner: LocalOrcInput,
        reads: Arc<Mutex<Vec<(u64, usize)>>>,
    }

    #[async_trait]
    impl OrcInput for RecordingInput {
        async fn len(&mut self) -> io::Result<u64> {
            self.inner.len().await
        }

        async fn read_exact(&mut self, offset: u64, length: usize) -> io::Result<Bytes> {
            self.reads
                .lock()
                .expect("record reads")
                .push((offset, length));
            self.inner.read_exact(offset, length).await
        }
    }

    fn runtime() -> CaptureRuntime {
        CaptureRuntime::new(
            "orc-test-v1",
            CaptureLimits {
                retained_bytes: 64 * 1024 * 1024,
                accounted_high_water_bytes: 512 * 1024 * 1024,
                metadata_source_read_bytes: 64 * 1024 * 1024,
                witnessed_subjects: 8,
                provider_paths: 8,
                opaque_handles: 8,
                deadline_millis: 60_000,
                max_blocking_tasks: 4,
                max_open_subjects: 4,
            },
        )
        .expect("valid ORC test runtime")
    }

    fn stream_at(offset: u64, length: usize) -> OrcStreamEvidence {
        OrcStreamEvidence {
            stream_reference: "orc-test-stream".to_owned(),
            stripe_ordinal: 0,
            stream_ordinal: 0,
            column_id: 1,
            kind: "DATA".to_owned(),
            offset,
            length: u64::try_from(length).expect("test Stream length"),
            section: "data",
            retained_entry_count: None,
        }
    }

    fn compression_header(payload_bytes: u32, original: bool) -> [u8; 3] {
        let length_and_flag = (payload_bytes << 1) | u32::from(original);
        let encoded = length_and_flag.to_le_bytes();
        [encoded[0], encoded[1], encoded[2]]
    }

    fn append_chunk(stored: &mut Vec<u8>, payload: &[u8], original: bool) {
        stored.extend_from_slice(&compression_header(
            u32::try_from(payload.len()).expect("test payload length"),
            original,
        ));
        stored.extend_from_slice(payload);
    }

    #[test]
    fn uncompressed_stream_has_one_exact_storage_extent() {
        let stored = b"uncompressed";
        let stream = stream_at(4096, stored.len());

        let page = storage_entries_page(stored, &stream, false, 0, 100, &runtime())
            .expect("uncompressed storage framing");

        assert_eq!(page.offset, 0);
        assert_eq!(page.limit, 100);
        assert_eq!(page.total, 1);
        assert_eq!(
            page.items,
            vec![OrcStorageEntry {
                ordinal: 0,
                kind: OrcStorageEntryKind::UncompressedExtent,
                stream_relative_offset: 0,
                file_offset: 4096,
                header_bytes: 0,
                payload_bytes: 12,
                stored_bytes: 12,
                decoded_bytes: Some(12),
            }]
        );
    }

    #[test]
    fn compressed_stream_distinguishes_original_and_compressed_chunks() {
        let mut stored = Vec::new();
        append_chunk(&mut stored, b"raw", true);
        append_chunk(&mut stored, &[0x78, 0x9c, 0x03, 0x00], false);
        let stream = stream_at(8192, stored.len());

        let page = storage_entries_page(&stored, &stream, true, 0, 100, &runtime())
            .expect("compressed storage framing");

        assert_eq!(page.total, 2);
        assert_eq!(
            page.items,
            vec![
                OrcStorageEntry {
                    ordinal: 0,
                    kind: OrcStorageEntryKind::OriginalChunk,
                    stream_relative_offset: 0,
                    file_offset: 8192,
                    header_bytes: 3,
                    payload_bytes: 3,
                    stored_bytes: 6,
                    decoded_bytes: Some(3),
                },
                OrcStorageEntry {
                    ordinal: 1,
                    kind: OrcStorageEntryKind::CompressedChunk,
                    stream_relative_offset: 6,
                    file_offset: 8198,
                    header_bytes: 3,
                    payload_bytes: 4,
                    stored_bytes: 7,
                    decoded_bytes: None,
                },
            ]
        );
    }

    #[test]
    fn compressed_stream_rejects_truncated_header_and_payload() {
        let truncated_header = [0_u8, 0_u8];
        let error = storage_entries_page(
            &truncated_header,
            &stream_at(0, truncated_header.len()),
            true,
            0,
            100,
            &runtime(),
        )
        .expect_err("truncated chunk header must fail closed");
        assert!(error.contains("header is truncated"));

        let mut truncated_payload = compression_header(4, false).to_vec();
        truncated_payload.extend_from_slice(&[0_u8; 3]);
        let error = storage_entries_page(
            &truncated_payload,
            &stream_at(0, truncated_payload.len()),
            true,
            0,
            100,
            &runtime(),
        )
        .expect_err("out-of-bounds chunk payload must fail closed");
        assert!(error.contains("payload exceeds the Stream extent"));
    }

    #[test]
    fn storage_framing_rejects_overflowing_retained_extent() {
        let error =
            storage_entries_page(&[0_u8], &stream_at(u64::MAX, 1), false, 0, 100, &runtime())
                .expect_err("overflowing Stream extent must fail closed");
        assert!(error.contains("Stream extent end overflow"));
    }

    #[test]
    fn compressed_storage_page_is_bounded_while_total_is_counted() {
        let mut stored = Vec::new();
        for ordinal in 0..700_u32 {
            append_chunk(
                &mut stored,
                &[u8::try_from(ordinal % 251).expect("test byte")],
                true,
            );
        }
        let stream = stream_at(100, stored.len());

        let page = storage_entries_page(&stored, &stream, true, 100, usize::MAX, &runtime())
            .expect("bounded compressed storage page");

        assert_eq!(page.offset, 100);
        assert_eq!(page.limit, 500);
        assert_eq!(page.total, 700);
        assert_eq!(page.items.len(), 500);
        assert_eq!(page.items.first().map(|entry| entry.ordinal), Some(100));
        assert_eq!(page.items.last().map(|entry| entry.ordinal), Some(599));
    }

    #[tokio::test]
    async fn captures_real_orc_structure_without_reading_data_streams() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../test-data/paimon/orc_append/bucket-0/",
            "data-c6910f02-789c-4d3c-98c7-426799cf1fec-0.orc"
        );
        let file = tokio::fs::File::open(path).await.expect("fixture");
        let reads = Arc::new(Mutex::new(Vec::new()));
        let runtime = runtime();
        let staged = stage_orc_open(
            RecordingInput {
                inner: LocalOrcInput::new(file),
                reads: Arc::clone(&reads),
            },
            "orc-test-arena",
            OrcOpenPolicy::default(),
            &runtime,
        )
        .await
        .expect("checked ORC structure");
        assert_eq!(staged.subject.overview().stripe_count, 1);
        assert!(!staged.subject.structure().schema.is_empty());
        assert!(
            staged
                .subject
                .structure()
                .streams
                .iter()
                .any(|stream| stream.kind == "DATA" && stream.retained_entry_count.is_none())
        );
        for stream in staged
            .subject
            .structure()
            .streams
            .iter()
            .filter(|stream| stream.section == "data")
        {
            let stream_end = stream.offset + stream.length;
            assert!(
                reads
                    .lock()
                    .expect("recorded reads")
                    .iter()
                    .all(|(offset, length)| {
                        let end = offset + u64::try_from(*length).expect("read length");
                        end <= stream.offset || *offset >= stream_end
                    })
            );
        }
        assert_eq!(runtime.progress().working_bytes, 0);
    }

    #[tokio::test]
    async fn introspects_real_zstd_stream_as_exact_storage_chunks() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../test-data/paimon/orc_append/bucket-0/",
            "data-c6910f02-789c-4d3c-98c7-426799cf1fec-0.orc"
        );
        let policy = OrcOpenPolicy::default();
        let open_runtime = runtime();
        let staged = stage_orc_open(
            LocalOrcInput::new(tokio::fs::File::open(path).await.expect("fixture for Open")),
            "orc-test-zstd-arena",
            policy,
            &open_runtime,
        )
        .await
        .expect("checked ORC structure");
        assert_eq!(staged.subject.overview().compression, "ZSTD");
        let stream = staged
            .subject
            .structure()
            .streams
            .iter()
            .find(|stream| stream.length > 0)
            .cloned()
            .expect("non-empty ZSTD Stream");

        let detail_runtime = runtime();
        let detail = introspect_orc_stream(
            &staged.subject,
            LocalOrcInput::new(
                tokio::fs::File::open(path)
                    .await
                    .expect("fixture for Detail"),
            ),
            OrcStreamDetailRequest {
                stripe_ordinal: stream.stripe_ordinal,
                stream_ordinal: stream.stream_ordinal,
                offset: 0,
                limit: 500,
            },
            policy,
            &detail_runtime,
        )
        .await
        .expect("bounded Stream Detail");

        assert!(detail.storage_entries.total > 0);
        assert_eq!(
            detail
                .storage_entries
                .items
                .iter()
                .map(|entry| entry.stored_bytes)
                .sum::<u64>(),
            stream.length
        );
        assert!(detail.storage_entries.items.iter().all(|entry| {
            entry.header_bytes == 3
                && entry.kind != OrcStorageEntryKind::UncompressedExtent
                && (entry.kind != OrcStorageEntryKind::CompressedChunk
                    || entry.decoded_bytes.is_none())
        }));
        assert_eq!(detail_runtime.progress().working_bytes, 0);
    }

    #[tokio::test]
    async fn exact_one_smaller_metadata_source_budget_rejects_the_same_fixture() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../test-data/paimon/orc_append/bucket-0/",
            "data-c6910f02-789c-4d3c-98c7-426799cf1fec-0.orc"
        );
        let file = tokio::fs::File::open(path).await.expect("fixture");
        let runtime = CaptureRuntime::new(
            "orc-test-small-source",
            CaptureLimits {
                metadata_source_read_bytes: 1,
                ..CaptureLimits {
                    retained_bytes: 64 * 1024 * 1024,
                    accounted_high_water_bytes: 512 * 1024 * 1024,
                    metadata_source_read_bytes: 64 * 1024 * 1024,
                    witnessed_subjects: 8,
                    provider_paths: 8,
                    opaque_handles: 8,
                    deadline_millis: 60_000,
                    max_blocking_tasks: 4,
                    max_open_subjects: 4,
                }
            },
        )
        .expect("valid small source runtime");
        let error = match stage_orc_open(
            LocalOrcInput::new(file),
            "orc-test-arena",
            OrcOpenPolicy::default(),
            &runtime,
        )
        .await
        {
            Err(error) => error,
            Ok(_) => panic!("source budget must reject Open"),
        };
        assert!(error.contains("MetadataSourceReadBytes"));
    }

    /// Every `Kind` the dependency can decode has a family. The exhaustive
    /// match already makes a new `Kind` a compile error; walking the raw proto
    /// numbers keeps this table honest should that match ever be loosened.
    #[test]
    fn every_orc_type_kind_has_a_family() {
        use proto::r#type::Kind;
        let expected = [
            (Kind::Boolean, DataTypeFamily::Boolean),
            (Kind::Byte, DataTypeFamily::Number),
            (Kind::Short, DataTypeFamily::Number),
            (Kind::Int, DataTypeFamily::Number),
            (Kind::Long, DataTypeFamily::Number),
            (Kind::Float, DataTypeFamily::Number),
            (Kind::Double, DataTypeFamily::Number),
            (Kind::Decimal, DataTypeFamily::Number),
            (Kind::String, DataTypeFamily::Text),
            (Kind::Varchar, DataTypeFamily::Text),
            (Kind::Char, DataTypeFamily::Text),
            (Kind::Binary, DataTypeFamily::Binary),
            (Kind::Timestamp, DataTypeFamily::Temporal),
            (Kind::TimestampInstant, DataTypeFamily::Temporal),
            (Kind::Date, DataTypeFamily::Temporal),
            (Kind::List, DataTypeFamily::Nested),
            (Kind::Map, DataTypeFamily::Nested),
            (Kind::Struct, DataTypeFamily::Nested),
            (Kind::Union, DataTypeFamily::Nested),
        ];
        for (kind, family) in expected {
            assert_eq!(type_family_of(kind), family, "{}", kind.as_str_name());
        }
        // The proto numbers its kinds densely from zero, so decoding upward
        // until one fails enumerates every kind the dependency knows.
        let known = (0..).map_while(|raw| Kind::try_from(raw).ok()).count();
        assert_eq!(known, expected.len(), "a Kind is missing from this table");
    }

    /// The family travels under the name the frontend contract reads, and
    /// the exact `kind` label beside it is untouched.
    #[test]
    fn a_schema_node_serialises_its_family_beside_the_kind() {
        let node = OrcSchemaNode {
            column_id: 3,
            field_name: Some("created_at".to_owned()),
            kind: "TIMESTAMP_INSTANT".to_owned(),
            type_family: DataTypeFamily::Temporal,
            children: Vec::new(),
            maximum_length: None,
            precision: None,
            scale: None,
        };
        let json = serde_json::to_value(&node).expect("a node serialises");
        assert_eq!(json["kind"], "TIMESTAMP_INSTANT");
        assert_eq!(json["typeFamily"], "temporal");
    }
}
