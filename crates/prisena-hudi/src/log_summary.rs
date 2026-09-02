use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use object_store::path::Path;
use object_store::{ObjectStore, ObjectStoreExt};

use crate::model::{HudiFailure, HudiOpenPolicy};

const MAGIC: &[u8; 6] = b"#HUDI#";

#[derive(Clone, Debug)]
pub(crate) struct ParsedLogFile {
    pub blocks: Vec<ParsedLogBlock>,
    pub evidence_bytes_read: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct ParsedLogBlock {
    pub ordinal: u64,
    pub file_format_version: u32,
    pub block_type: String,
    pub instant_time: Option<String>,
    pub target_instant_time: Option<String>,
    pub compacted_block_times: Vec<String>,
    pub block_identifier: Option<String>,
    pub is_partial: Option<String>,
    pub content_bytes: u64,
    pub header: BTreeMap<String, String>,
    pub footer: BTreeMap<String, String>,
}

pub(crate) async fn parse_log_blocks(
    store: Arc<dyn ObjectStore>,
    path: &Path,
    object_size: u64,
    policy: &HudiOpenPolicy,
) -> Result<ParsedLogFile, HudiFailure> {
    let mut reader = RangeReader {
        store,
        path: path.clone(),
        object_size,
        position: 0,
        bytes_read: 0,
        metadata_entries: 0,
        compacted_block_times: 0,
        policy,
    };
    let mut blocks = Vec::new();
    while reader.position < object_size {
        check_parser_bound(
            "logBlocks",
            u64::try_from(blocks.len() + 1).unwrap_or(u64::MAX),
            policy.max_log_blocks,
        )?;
        let magic_position = reader.position;
        let magic = reader.read_exact(6, "Hudi log magic", object_size).await?;
        if magic.as_slice() != MAGIC {
            return Err(decode_error(format!(
                "invalid Hudi log magic at byte {magic_position}"
            )));
        }
        let block_length = reader.read_u64("block length", object_size).await?;
        let block_end = magic_position
            .checked_add(6)
            .and_then(|value| value.checked_add(8))
            .and_then(|value| value.checked_add(block_length))
            .ok_or_else(|| decode_error("Hudi log block length overflow"))?;
        if block_end > object_size {
            return Err(decode_error(format!(
                "Hudi log block ending at {block_end} exceeds file length {object_size}"
            )));
        }
        let framing_end = block_end
            .checked_sub(8)
            .ok_or_else(|| decode_error("Hudi log block is shorter than its trailing length"))?;

        let version = reader.read_u32("log format version", framing_end).await?;
        if version != 1 {
            return Err(HudiFailure::Unsupported {
                code: "hudiLogFormatVersion".to_string(),
                message: format!("only Hudi log format version 1 is admitted, found {version}"),
            });
        }
        let block_type_number = reader.read_u32("log block type", framing_end).await?;
        let block_type = block_type_name(block_type_number)?.to_string();
        let header = reader.read_metadata("header", framing_end).await?;
        let content_bytes = reader.read_u64("content length", framing_end).await?;
        let after_content = reader
            .position
            .checked_add(content_bytes)
            .ok_or_else(|| decode_error("Hudi log content length overflow"))?;
        if after_content > framing_end {
            return Err(decode_error(
                "Hudi log content extends beyond the enclosing block",
            ));
        }
        // Content is intentionally not fetched or retained at Open.
        reader.position = after_content;
        let footer = reader.read_metadata("footer", framing_end).await?;
        let trailing_length = reader.read_u64("trailing block length", block_end).await?;
        let expected_trailing_length = block_length
            .checked_add(MAGIC.len() as u64)
            .ok_or_else(|| decode_error("Hudi log trailing length overflow"))?;
        if trailing_length != expected_trailing_length {
            return Err(decode_error(format!(
                "Hudi log trailing length {trailing_length} disagrees with {expected_trailing_length}"
            )));
        }
        if reader.position != block_end {
            return Err(decode_error(format!(
                "Hudi log block parser ended at {}, expected {block_end}",
                reader.position
            )));
        }

        let compacted_block_times = header
            .get("compactedBlockTimes")
            .map(|value| {
                let values = value
                    .split(',')
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string)
                    .collect::<Vec<_>>();
                Ok(values)
            })
            .transpose()?
            .unwrap_or_default();
        reader.compacted_block_times = reader
            .compacted_block_times
            .checked_add(u64::try_from(compacted_block_times.len()).unwrap_or(u64::MAX))
            .ok_or_else(|| decode_error("compacted-block reference count overflow"))?;
        check_parser_bound(
            "compactedBlockTimes",
            reader.compacted_block_times,
            policy.max_compacted_block_times,
        )?;
        blocks.push(ParsedLogBlock {
            ordinal: u64::try_from(blocks.len()).unwrap_or(u64::MAX),
            file_format_version: version,
            block_type,
            instant_time: header.get("instantTime").cloned(),
            target_instant_time: header.get("targetInstantTime").cloned(),
            compacted_block_times,
            block_identifier: header.get("blockIdentifier").cloned(),
            is_partial: header.get("isPartial").cloned(),
            content_bytes,
            header,
            footer,
        });
    }
    Ok(ParsedLogFile {
        blocks,
        evidence_bytes_read: reader.bytes_read,
    })
}

struct RangeReader<'a> {
    store: Arc<dyn ObjectStore>,
    path: Path,
    object_size: u64,
    position: u64,
    bytes_read: u64,
    metadata_entries: u64,
    compacted_block_times: u64,
    policy: &'a HudiOpenPolicy,
}

impl RangeReader<'_> {
    async fn read_metadata(
        &mut self,
        label: &str,
        enclosing_end: u64,
    ) -> Result<BTreeMap<String, String>, HudiFailure> {
        let count = u64::from(
            self.read_u32(&format!("{label} entry count"), enclosing_end)
                .await?,
        );
        self.metadata_entries = self
            .metadata_entries
            .checked_add(count)
            .ok_or_else(|| decode_error("Hudi log metadata entry count overflow"))?;
        check_parser_bound(
            "logMetadataEntries",
            self.metadata_entries,
            self.policy.max_log_metadata_entries,
        )?;
        let capacity = usize::try_from(count).map_err(|_| HudiFailure::BoundExceeded {
            axis: "logMetadataEntries".to_string(),
            attempted: count.to_string(),
            limit: self.policy.max_log_metadata_entries.to_string(),
        })?;
        let mut values = BTreeMap::new();
        // The bounded capacity proves this loop and all allocations are policy-sized.
        for _ in 0..capacity {
            let key = self
                .read_u32(&format!("{label} key"), enclosing_end)
                .await?;
            let key = metadata_key_name(key)?;
            let value_length = u64::from(
                self.read_u32(&format!("{label} value length"), enclosing_end)
                    .await?,
            );
            check_parser_bound(
                "logMetadataValueBytes",
                value_length,
                self.policy.max_log_metadata_value_bytes,
            )?;
            let remaining = enclosing_end.saturating_sub(self.position);
            if value_length > remaining {
                return Err(decode_error(format!(
                    "Hudi log {label} value length {value_length} exceeds remaining enclosing bytes {remaining}"
                )));
            }
            let bytes = self
                .read_exact(value_length, &format!("{label} value"), enclosing_end)
                .await?;
            let value = String::from_utf8(bytes).map_err(|error| {
                decode_error(format!("Hudi log {label} value is not UTF-8: {error}"))
            })?;
            values.insert(key.to_string(), value);
        }
        Ok(values)
    }

    async fn read_u32(&mut self, label: &str, end: u64) -> Result<u32, HudiFailure> {
        let bytes = self.read_exact(4, label, end).await?;
        Ok(u32::from_be_bytes(bytes.try_into().map_err(|_| {
            decode_error(format!("could not decode {label}"))
        })?))
    }

    async fn read_u64(&mut self, label: &str, end: u64) -> Result<u64, HudiFailure> {
        let bytes = self.read_exact(8, label, end).await?;
        Ok(u64::from_be_bytes(bytes.try_into().map_err(|_| {
            decode_error(format!("could not decode {label}"))
        })?))
    }

    async fn read_exact(
        &mut self,
        length: u64,
        label: &str,
        enclosing_end: u64,
    ) -> Result<Vec<u8>, HudiFailure> {
        let end = self
            .position
            .checked_add(length)
            .ok_or_else(|| decode_error(format!("{label} range overflow")))?;
        if end > enclosing_end || end > self.object_size {
            return Err(decode_error(format!(
                "could not read {label}: range {}..{end} exceeds enclosing boundary {enclosing_end}",
                self.position
            )));
        }
        let next_total = self
            .bytes_read
            .checked_add(length)
            .ok_or_else(|| decode_error("Hudi log evidence byte count overflow"))?;
        check_parser_bound(
            "logMetadataBytes",
            next_total,
            self.policy.max_log_metadata_bytes,
        )?;
        let range: Range<u64> = self.position..end;
        let bytes = self
            .store
            .get_range(&self.path, range)
            .await
            .map_err(HudiFailure::upstream)?;
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) != length {
            return Err(decode_error(format!(
                "could not read {label}: expected {length} bytes, received {}",
                bytes.len()
            )));
        }
        self.position = end;
        self.bytes_read = next_total;
        Ok(bytes.to_vec())
    }
}

fn check_parser_bound(axis: &str, attempted: u64, limit: u64) -> Result<(), HudiFailure> {
    if attempted > limit {
        Err(HudiFailure::BoundExceeded {
            axis: axis.to_string(),
            attempted: attempted.to_string(),
            limit: limit.to_string(),
        })
    } else {
        Ok(())
    }
}

fn metadata_key_name(key: u32) -> Result<&'static str, HudiFailure> {
    match key {
        0 => Ok("instantTime"),
        1 => Ok("targetInstantTime"),
        2 => Ok("schema"),
        3 => Ok("commandBlockType"),
        4 => Ok("compactedBlockTimes"),
        5 => Ok("recordPositions"),
        6 => Ok("blockIdentifier"),
        7 => Ok("isPartial"),
        8 => Ok("baseFileInstantTimeOfPositions"),
        value => Err(HudiFailure::Unsupported {
            code: "hudiLogMetadataKey".to_string(),
            message: format!("Hudi log metadata key ordinal {value} is not admitted"),
        }),
    }
}

fn block_type_name(value: u32) -> Result<&'static str, HudiFailure> {
    match value {
        0 => Ok("command"),
        1 => Ok("delete"),
        2 => Ok("corrupted"),
        3 => Ok("avroData"),
        4 => Ok("hfileData"),
        5 => Ok("parquetData"),
        6 => Ok("cdcData"),
        value => Err(HudiFailure::Unsupported {
            code: "hudiLogBlockType".to_string(),
            message: format!("Hudi log block type ordinal {value} is not admitted"),
        }),
    }
}

fn decode_error(message: impl Into<String>) -> HudiFailure {
    HudiFailure::Decode {
        message: message.into(),
    }
}
