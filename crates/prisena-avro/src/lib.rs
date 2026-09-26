//! Avro Object Container File structure behind one source-neutral leaf Module.

pub mod quick_look;

#[cfg(test)]
mod fragmented_ocf_tests;

use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::sync::Arc;

use arrow_avro::reader::{Reader, ReaderBuilder};
use async_trait::async_trait;
use base64::Engine as _;
use bytes::Bytes;
use prisena_capture::{CaptureRuntime, RetainedAudit};
use prisena_model::{AvroOpenBudget, CommandResult, DataTypeFamily, page_bounds};
use serde::Serialize;

/// The checked vendored reader type used by source-neutral Worker adapters.
pub type CheckedAvroReader<R> = Reader<R>;

#[async_trait]
pub trait AvroInput: Send {
    async fn len(&mut self) -> io::Result<u64>;
    async fn is_empty(&mut self) -> io::Result<bool> {
        self.len().await.map(|length| length == 0)
    }
    async fn read_exact(&mut self, offset: u64, length: usize) -> io::Result<Bytes>;
}

pub struct LocalAvroInput {
    file: tokio::fs::File,
}

impl LocalAvroInput {
    pub fn new(file: tokio::fs::File) -> Self {
        Self { file }
    }
}

#[async_trait]
impl AvroInput for LocalAvroInput {
    async fn len(&mut self) -> io::Result<u64> {
        Ok(self.file.metadata().await?.len())
    }

    async fn read_exact(&mut self, offset: u64, length: usize) -> io::Result<Bytes> {
        use tokio::io::{AsyncReadExt, AsyncSeekExt};
        self.file.seek(std::io::SeekFrom::Start(offset)).await?;
        let mut bytes = vec![0; length];
        self.file.read_exact(&mut bytes).await?;
        Ok(bytes.into())
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvroOverview {
    pub source_bytes: u64,
    pub header_bytes: u64,
    pub codec: String,
    pub metadata_entry_count: usize,
    pub schema_node_count: usize,
    pub block_count: usize,
    pub object_count: u64,
    pub owned_string_bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvroMetadataEntry {
    pub map_block_ordinal: usize,
    pub ordinal: usize,
    pub key: String,
    pub value_bytes: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvroSchemaNode {
    pub pointer: String,
    pub kind: String,
    pub name: Option<String>,
    pub type_family: DataTypeFamily,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvroBlockEvidence {
    pub block_reference: String,
    pub ordinal: usize,
    pub framing_offset: u64,
    pub payload_offset: u64,
    pub stored_bytes: u64,
    pub object_count: u64,
    pub sync_offset: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvroBlockDetail {
    pub block: AvroBlockEvidence,
    pub stored_sample_base64: String,
    pub sampled_bytes: usize,
    pub sample_truncated: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvroPage<T> {
    pub offset: usize,
    pub limit: usize,
    pub total: usize,
    pub items: Vec<T>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvroHeaderEvidence {
    pub overview: AvroOverview,
    pub writer_schema_json: String,
}

fn page<T: Clone>(items: &[T], offset: usize, limit: usize) -> AvroPage<T> {
    let (start, end, effective_limit) = page_bounds(items.len(), offset, limit);
    AvroPage {
        offset: start,
        limit: effective_limit,
        total: items.len(),
        items: items[start..end].to_vec(),
    }
}

#[derive(Clone)]
pub struct AvroSubject {
    overview: AvroOverview,
    writer_schema_json: Arc<str>,
    metadata: Arc<[AvroMetadataEntry]>,
    schema: Arc<[AvroSchemaNode]>,
    blocks: Arc<[AvroBlockEvidence]>,
    retained_bytes: u64,
}

impl AvroSubject {
    pub fn overview(&self) -> &AvroOverview {
        &self.overview
    }

    pub fn writer_schema_json(&self) -> &str {
        &self.writer_schema_json
    }

    pub fn header(&self) -> AvroHeaderEvidence {
        AvroHeaderEvidence {
            overview: self.overview.clone(),
            writer_schema_json: self.writer_schema_json.to_string(),
        }
    }

    pub fn metadata_page(&self, offset: usize, limit: usize) -> AvroPage<AvroMetadataEntry> {
        page(&self.metadata, offset, limit)
    }

    pub fn schema_page(&self, offset: usize, limit: usize) -> AvroPage<AvroSchemaNode> {
        page(&self.schema, offset, limit)
    }

    pub fn blocks_page(&self, offset: usize, limit: usize) -> AvroPage<AvroBlockEvidence> {
        page(&self.blocks, offset, limit)
    }

    /// Every Data Block this Session retained, in file order.
    ///
    /// A page is the right shape for a listing, which is bounded by a reader's
    /// screen; a projection crosses the whole retained inventory at once and
    /// bounds itself by folding (ADR-0087), so it reads the arena directly
    /// rather than walking pages of it.
    pub fn blocks(&self) -> &[AvroBlockEvidence] {
        &self.blocks
    }

    pub fn retained_bytes(&self) -> u64 {
        self.retained_bytes
    }
}

pub struct StagedAvroOpen {
    pub subject: AvroSubject,
    pub retained_audit: RetainedAudit,
}

pub async fn stage_avro_open<I: AvroInput>(
    mut input: I,
    arena_id: &str,
    policy: &AvroOpenBudget,
    runtime: &CaptureRuntime,
) -> CommandResult<StagedAvroOpen> {
    let source_len = input.len().await.map_err(|error| error.to_string())?;
    if source_len < 4 + 1 + 16 {
        return Err("Avro OCF source is too short".to_owned());
    }
    let magic = read(&mut input, 0, 4, runtime).await?;
    if magic.as_ref() != b"Obj\x01" {
        return Err("Avro OCF magic is missing".to_owned());
    }
    let mut cursor = 4_u64;
    let mut map_block_ordinal = 0_usize;
    let mut entries = Vec::new();
    let mut values = Vec::<(String, Bytes)>::new();
    let mut seen = BTreeSet::new();
    loop {
        let count = read_long(&mut input, &mut cursor, runtime).await?;
        if count == 0 {
            break;
        }
        let entry_count = if count < 0 {
            let declared = read_long(&mut input, &mut cursor, runtime).await?;
            if declared < 0 {
                return Err("Avro metadata map block byte size is negative".to_owned());
            }
            count.unsigned_abs()
        } else {
            u64::try_from(count).map_err(|_| "Avro metadata count overflow".to_owned())?
        };
        for _ in 0..entry_count {
            if u64::try_from(entries.len()).unwrap_or(u64::MAX) >= policy.metadata_entries {
                return Err("Avro metadata entry count exceeds Open policy".to_owned());
            }
            let key = read_bytes(&mut input, &mut cursor, policy.header_bytes, runtime).await?;
            let key = String::from_utf8(key.to_vec())
                .map_err(|_| "Avro metadata key is not UTF-8".to_owned())?;
            if !seen.insert(key.clone()) {
                return Err(format!("Avro metadata key `{key}` is duplicated"));
            }
            let value = read_bytes(&mut input, &mut cursor, policy.header_bytes, runtime).await?;
            entries.push(AvroMetadataEntry {
                map_block_ordinal,
                ordinal: entries.len(),
                key: key.clone(),
                value_bytes: value.len(),
            });
            values.push((key, value));
        }
        map_block_ordinal = map_block_ordinal.saturating_add(1);
        if cursor > policy.header_bytes {
            return Err("Avro Header exceeds Open policy".to_owned());
        }
    }
    let sync = read(&mut input, cursor, 16, runtime).await?;
    cursor = cursor
        .checked_add(16)
        .ok_or("Avro Header extent overflow")?;
    let schema_bytes = values
        .iter()
        .find(|(key, _)| key == "avro.schema")
        .map(|(_, value)| value)
        .ok_or_else(|| "Avro Header has no writer schema".to_owned())?;
    let writer_schema_json = std::str::from_utf8(schema_bytes)
        .map_err(|_| "Avro writer schema is not UTF-8".to_owned())?
        .to_owned();
    let schema_json: serde_json::Value = serde_json::from_str(&writer_schema_json)
        .map_err(|error| format!("Avro writer schema JSON is invalid: {error}"))?;
    let mut schema = Vec::new();
    collect_schema_nodes(&schema_json, "$", &mut schema, policy.schema_nodes)?;
    let codec = values
        .iter()
        .find(|(key, _)| key == "avro.codec")
        .map(|(_, value)| std::str::from_utf8(value).map(str::to_owned))
        .transpose()
        .map_err(|_| "Avro codec label is not UTF-8".to_owned())?
        .unwrap_or_else(|| "null".to_owned());
    if !matches!(
        codec.as_str(),
        "null" | "deflate" | "snappy" | "zstandard" | "bzip2" | "xz"
    ) {
        return Err(format!("Unsupported Avro codec `{codec}`"));
    }
    let header_bytes = cursor;
    let mut blocks = Vec::new();
    let mut object_count = 0_u64;
    while cursor < source_len {
        if u64::try_from(blocks.len()).unwrap_or(u64::MAX) >= policy.blocks {
            return Err("Avro Block count exceeds Open policy".to_owned());
        }
        let framing_offset = cursor;
        let count = read_long(&mut input, &mut cursor, runtime).await?;
        let stored = read_long(&mut input, &mut cursor, runtime).await?;
        if count < 0 || stored < 0 {
            return Err("Avro Block count and stored size must be non-negative".to_owned());
        }
        let count = u64::try_from(count).map_err(|_| "Avro Block count overflow".to_owned())?;
        let stored = u64::try_from(stored).map_err(|_| "Avro Block size overflow".to_owned())?;
        if stored > policy.stored_block_bytes {
            return Err("Avro stored Block exceeds Open policy".to_owned());
        }
        let payload_offset = cursor;
        let sync_offset = payload_offset
            .checked_add(stored)
            .ok_or_else(|| "Avro Block extent overflow".to_owned())?;
        let end = sync_offset
            .checked_add(16)
            .ok_or_else(|| "Avro Block sync extent overflow".to_owned())?;
        if end > source_len {
            return Err("Avro Block exceeds source length".to_owned());
        }
        let observed_sync = read(&mut input, sync_offset, 16, runtime).await?;
        if observed_sync != sync {
            return Err("Avro Block sync marker does not match the Header".to_owned());
        }
        blocks.push(AvroBlockEvidence {
            block_reference: format!("{arena_id}:block:{}", blocks.len()),
            ordinal: blocks.len(),
            framing_offset,
            payload_offset,
            stored_bytes: stored,
            object_count: count,
            sync_offset,
        });
        object_count = object_count
            .checked_add(count)
            .ok_or_else(|| "Avro object count overflow".to_owned())?;
        cursor = end;
    }
    if cursor != source_len {
        return Err("Avro OCF has trailing or partial framing".to_owned());
    }
    let owned_string_bytes = std::iter::once(writer_schema_json.len())
        .chain(std::iter::once(codec.len()))
        .chain(entries.iter().map(|entry| entry.key.len()))
        .chain(schema.iter().flat_map(|node| {
            [
                node.pointer.len(),
                node.kind.len(),
                node.name.as_ref().map_or(0, String::len),
            ]
        }))
        .chain(blocks.iter().map(|block| block.block_reference.len()))
        .try_fold(0_u64, |total, length| {
            total.checked_add(u64::try_from(length).ok()?)
        })
        .ok_or_else(|| "Avro owned-string accounting overflow".to_owned())?;
    let overview = AvroOverview {
        source_bytes: source_len,
        header_bytes,
        codec,
        metadata_entry_count: entries.len(),
        schema_node_count: schema.len(),
        block_count: blocks.len(),
        object_count,
        owned_string_bytes,
    };
    let retained_bytes =
        retained_upper(&overview, &writer_schema_json, &entries, &schema, &blocks)?;
    if retained_bytes > policy.subject_retained_bytes {
        return Err("Avro subject retained bytes exceed Open policy".to_owned());
    }
    let subject = AvroSubject {
        overview,
        writer_schema_json: Arc::from(writer_schema_json),
        metadata: entries.into(),
        schema: schema.into(),
        blocks: blocks.into(),
        retained_bytes,
    };
    Ok(StagedAvroOpen {
        retained_audit: RetainedAudit {
            retained_bytes,
            witnessed_subjects: 1,
            provider_paths: 0,
            opaque_handles: 0,
        },
        subject,
    })
}

pub async fn introspect_avro_block<I: AvroInput>(
    subject: &AvroSubject,
    mut input: I,
    block_ordinal: usize,
    runtime: &CaptureRuntime,
) -> CommandResult<AvroBlockDetail> {
    let block = subject
        .blocks_page(block_ordinal, 1)
        .items
        .into_iter()
        .next()
        .filter(|block| block.ordinal == block_ordinal)
        .ok_or_else(|| "That Avro Block identity is not retained by this Session".to_owned())?;
    let sample_len = usize::try_from(block.stored_bytes.min(64)).unwrap_or(64);
    let sample = read(&mut input, block.payload_offset, sample_len, runtime).await?;
    Ok(AvroBlockDetail {
        sample_truncated: block.stored_bytes > u64::try_from(sample_len).unwrap_or(u64::MAX),
        stored_sample_base64: base64::engine::general_purpose::STANDARD.encode(sample),
        sampled_bytes: sample_len,
        block,
    })
}

pub fn checked_arrow_reader(
    path: &Path,
    policy: &AvroOpenBudget,
) -> CommandResult<Reader<std::io::BufReader<std::fs::File>>> {
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    checked_arrow_reader_from_bufread(std::io::BufReader::new(file), policy)
}

pub fn checked_arrow_reader_from_bufread<R: std::io::BufRead>(
    reader: R,
    policy: &AvroOpenBudget,
) -> CommandResult<Reader<R>> {
    ReaderBuilder::new()
        .with_block_limits(
            usize::try_from(policy.stored_block_bytes)
                .map_err(|_| "Avro stored Block limit does not fit platform".to_owned())?,
            usize::try_from(policy.decompressed_block_bytes)
                .map_err(|_| "Avro decoded Block limit does not fit platform".to_owned())?,
        )
        .build(reader)
        .map_err(|error| error.to_string())
}

async fn read<I: AvroInput>(
    input: &mut I,
    offset: u64,
    length: usize,
    runtime: &CaptureRuntime,
) -> CommandResult<Bytes> {
    runtime
        .charge_metadata_source_read(u64::try_from(length).unwrap_or(u64::MAX))
        .map_err(|error| error.to_string())?;
    input
        .read_exact(offset, length)
        .await
        .map_err(|error| error.to_string())
}

async fn read_long<I: AvroInput>(
    input: &mut I,
    cursor: &mut u64,
    runtime: &CaptureRuntime,
) -> CommandResult<i64> {
    let mut raw = 0_u64;
    for shift in (0..70).step_by(7) {
        let byte = read(input, *cursor, 1, runtime).await?[0];
        *cursor = cursor.checked_add(1).ok_or("Avro cursor overflow")?;
        if shift == 63 && byte > 1 {
            return Err("Avro long is overlong or overflows 64 bits".to_owned());
        }
        raw |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok((raw >> 1) as i64 ^ -((raw & 1) as i64));
        }
    }
    Err("Avro long is overlong".to_owned())
}

async fn read_bytes<I: AvroInput>(
    input: &mut I,
    cursor: &mut u64,
    max: u64,
    runtime: &CaptureRuntime,
) -> CommandResult<Bytes> {
    let length = read_long(input, cursor, runtime).await?;
    if length < 0 {
        return Err("Avro byte-string length is negative".to_owned());
    }
    let length = u64::try_from(length).map_err(|_| "Avro length overflow".to_owned())?;
    if length > max {
        return Err("Avro Header value exceeds Open policy".to_owned());
    }
    let bytes = read(
        input,
        *cursor,
        usize::try_from(length).map_err(|_| "Avro length does not fit platform".to_owned())?,
        runtime,
    )
    .await?;
    *cursor = cursor.checked_add(length).ok_or("Avro extent overflow")?;
    Ok(bytes)
}

/// The Data Type family of one writer-schema node, read from the Avro
/// specification's own vocabulary rather than from the `kind` label
/// (ADR-0098): a `logicalType` first, because a `timestamp-micros` is a
/// `long` only in storage, then the type keyword.
///
/// A keyword the specification does not define is a reference to a named
/// type, whose definition this node does not carry, so it lands in `Other`
/// and says so rather than being guessed from the name.
fn type_family_of(value: &serde_json::Value) -> DataTypeFamily {
    match value {
        serde_json::Value::String(keyword) => type_family_of_keyword(keyword),
        // A union is only ever written as the array of its branches.
        serde_json::Value::Array(_) => DataTypeFamily::Nested,
        serde_json::Value::Object(object) => object
            .get("logicalType")
            .and_then(serde_json::Value::as_str)
            .and_then(type_family_of_logical_type)
            .unwrap_or_else(|| {
                object
                    .get("type")
                    .and_then(serde_json::Value::as_str)
                    .map_or(DataTypeFamily::Other, type_family_of_keyword)
            }),
        // The collector refuses these shapes before a family is asked for.
        _ => DataTypeFamily::Other,
    }
}

/// The family a logical type fixes, or `None` for one the specification does
/// not define, which leaves the underlying type keyword to speak.
fn type_family_of_logical_type(logical_type: &str) -> Option<DataTypeFamily> {
    match logical_type {
        "date"
        | "time-millis"
        | "time-micros"
        | "timestamp-millis"
        | "timestamp-micros"
        | "timestamp-nanos"
        | "local-timestamp-millis"
        | "local-timestamp-micros"
        | "local-timestamp-nanos"
        | "duration" => Some(DataTypeFamily::Temporal),
        "decimal" | "big-decimal" => Some(DataTypeFamily::Number),
        "uuid" => Some(DataTypeFamily::Text),
        _ => None,
    }
}

/// The family of a type keyword: the specification's primitive and complex
/// names, plus the `union` label the collector gives an array node.
fn type_family_of_keyword(keyword: &str) -> DataTypeFamily {
    match keyword {
        "boolean" => DataTypeFamily::Boolean,
        "int" | "long" | "float" | "double" => DataTypeFamily::Number,
        "bytes" | "fixed" => DataTypeFamily::Binary,
        "string" | "enum" => DataTypeFamily::Text,
        "record" | "array" | "map" | "union" => DataTypeFamily::Nested,
        // `null` is a real type with no family; anything else names a type
        // defined elsewhere in the schema.
        _ => DataTypeFamily::Other,
    }
}

fn collect_schema_nodes(
    value: &serde_json::Value,
    pointer: &str,
    output: &mut Vec<AvroSchemaNode>,
    limit: u64,
) -> CommandResult<()> {
    if u64::try_from(output.len()).unwrap_or(u64::MAX) >= limit {
        return Err("Avro writer Schema node count exceeds Open policy".to_owned());
    }
    let (kind, name) = match value {
        serde_json::Value::String(kind) => (kind.clone(), None),
        serde_json::Value::Array(_) => ("union".to_owned(), None),
        serde_json::Value::Object(object) => (
            object
                .get("type")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("complex")
                .to_owned(),
            object
                .get("name")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
        ),
        _ => return Err("Avro writer Schema node has an invalid JSON shape".to_owned()),
    };
    output.push(AvroSchemaNode {
        pointer: pointer.to_owned(),
        kind,
        name,
        type_family: type_family_of(value),
    });
    match value {
        serde_json::Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                collect_schema_nodes(item, &format!("{pointer}/{index}"), output, limit)?;
            }
        }
        serde_json::Value::Object(object) => {
            if let Some(fields) = object.get("fields").and_then(serde_json::Value::as_array) {
                for (index, field) in fields.iter().enumerate() {
                    let field_type = field.get("type").ok_or("Avro field has no type")?;
                    collect_schema_nodes(
                        field_type,
                        &format!("{pointer}/fields/{index}"),
                        output,
                        limit,
                    )?;
                }
            }
            if let Some(items) = object.get("items") {
                collect_schema_nodes(items, &format!("{pointer}/items"), output, limit)?;
            }
            if let Some(values) = object.get("values") {
                collect_schema_nodes(values, &format!("{pointer}/values"), output, limit)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn retained_upper(
    overview: &AvroOverview,
    writer_schema: &str,
    metadata: &[AvroMetadataEntry],
    schema: &[AvroSchemaNode],
    blocks: &[AvroBlockEvidence],
) -> CommandResult<u64> {
    let bytes = serde_json::to_vec(&(overview, metadata, schema, blocks))
        .map_err(|error| error.to_string())?
        .len()
        .checked_add(writer_schema.len())
        .and_then(|value| value.checked_mul(2))
        .ok_or_else(|| "Avro retained upper bound overflow".to_owned())?;
    u64::try_from(bytes).map_err(|_| "Avro retained upper bound does not fit u64".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_capture::CaptureLimits;

    fn runtime() -> CaptureRuntime {
        CaptureRuntime::new(
            "avro-test-v1",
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
        .unwrap()
    }

    #[tokio::test]
    async fn captures_real_paimon_avro_ocf_without_reading_complete_payloads() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../test-data/paimon/avro_append/bucket-0/",
            "data-2e266fb3-7fcd-4f01-82c9-4e8cfeb446a2-0.avro"
        );
        let file = tokio::fs::File::open(path).await.unwrap();
        let staged = stage_avro_open(
            LocalAvroInput::new(file),
            "avro-test",
            &AvroOpenBudget {
                subject_retained_bytes: 64 * 1024 * 1024,
                header_bytes: 8 * 1024 * 1024,
                metadata_entries: 4096,
                schema_nodes: 8192,
                blocks: 100_000,
                stored_block_bytes: 128 * 1024 * 1024,
                decompressed_block_bytes: 128 * 1024 * 1024,
            },
            &runtime(),
        )
        .await
        .unwrap();
        assert_eq!(staged.subject.overview().block_count, 1);
        assert_eq!(staged.subject.overview().object_count, 1);
        assert!(staged.subject.overview().schema_node_count >= 3);
        let reader = checked_arrow_reader(
            Path::new(path),
            &AvroOpenBudget {
                subject_retained_bytes: 64 * 1024 * 1024,
                header_bytes: 8 * 1024 * 1024,
                metadata_entries: 4096,
                schema_nodes: 8192,
                blocks: 100_000,
                stored_block_bytes: 128 * 1024 * 1024,
                decompressed_block_bytes: 128 * 1024 * 1024,
            },
        )
        .unwrap();
        assert!(!reader.schema().fields().is_empty());
    }

    #[test]
    fn writer_schema_nodes_classify_from_the_specification_vocabulary() {
        let classify = |text: &str| {
            type_family_of(&serde_json::from_str::<serde_json::Value>(text).expect("valid JSON"))
        };
        assert_eq!(classify(r#""string""#), DataTypeFamily::Text);
        assert_eq!(classify(r#""long""#), DataTypeFamily::Number);
        assert_eq!(classify(r#""boolean""#), DataTypeFamily::Boolean);
        assert_eq!(classify(r#""bytes""#), DataTypeFamily::Binary);
        assert_eq!(classify(r#""null""#), DataTypeFamily::Other);
        assert_eq!(classify(r#"["null", "string"]"#), DataTypeFamily::Nested);
        assert_eq!(
            classify(r#"{"type": "long", "logicalType": "timestamp-micros"}"#),
            DataTypeFamily::Temporal
        );
        assert_eq!(
            classify(r#"{"type": "fixed", "name": "d", "size": 12, "logicalType": "duration"}"#),
            DataTypeFamily::Temporal
        );
        assert_eq!(
            classify(r#"{"type": "bytes", "logicalType": "decimal", "precision": 10, "scale": 2}"#),
            DataTypeFamily::Number
        );
        assert_eq!(
            classify(r#"{"type": "string", "logicalType": "uuid"}"#),
            DataTypeFamily::Text
        );
        // An unknown logical type is an annotation, not a type: the keyword speaks.
        assert_eq!(
            classify(r#"{"type": "int", "logicalType": "house-number"}"#),
            DataTypeFamily::Number
        );
        assert_eq!(
            classify(r#"{"type": "record", "name": "r", "fields": []}"#),
            DataTypeFamily::Nested
        );
        assert_eq!(classify(r#"{"name": "orphan"}"#), DataTypeFamily::Other);
        assert_eq!(classify(r#""com.example.Address""#), DataTypeFamily::Other);
    }

    /// The family travels under the name the frontend contract reads, and
    /// the `kind` label beside it is exactly what it was before.
    #[test]
    fn collected_schema_nodes_carry_the_family_beside_the_kind() {
        let schema: serde_json::Value = serde_json::from_str(
            r#"{"type": "record", "name": "event", "fields": [
                {"name": "at", "type": {"type": "long", "logicalType": "timestamp-millis"}},
                {"name": "tags", "type": ["null", {"type": "array", "items": "string"}]},
                {"name": "home", "type": "com.example.Address"},
                {"name": "shape", "type": {"name": "no-type"}}
            ]}"#,
        )
        .expect("valid JSON");
        let mut nodes = Vec::new();
        collect_schema_nodes(&schema, "", &mut nodes, 64).expect("a small schema collects");
        let json = serde_json::to_value(&nodes).expect("nodes serialise");
        let node = |pointer: &str| {
            json.as_array()
                .expect("an array of nodes")
                .iter()
                .find(|node| node["pointer"] == pointer)
                .unwrap_or_else(|| panic!("no node at {pointer}"))
                .clone()
        };
        for (pointer, kind, family) in [
            ("", "record", "nested"),
            ("/fields/0", "long", "temporal"),
            ("/fields/1", "union", "nested"),
            ("/fields/1/0", "null", "other"),
            ("/fields/1/1", "array", "nested"),
            ("/fields/1/1/items", "string", "text"),
            ("/fields/2", "com.example.Address", "other"),
            ("/fields/3", "complex", "other"),
        ] {
            let node = node(pointer);
            assert_eq!(node["kind"], kind, "kind at {pointer}");
            assert_eq!(node["typeFamily"], family, "family at {pointer}");
        }
    }
}
