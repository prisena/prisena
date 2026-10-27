use crate::{AvroOpenBudget, AvroSchemaNode, reserve_one, schema};
use prisena_json::JsonStats;
use std::io::{Read, Seek, SeekFrom};
use std::mem::size_of;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvroMetadata {
    pub key: String,
    pub value: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvroBlock {
    pub ordinal: u32,
    /// Start of the count/size varints, in original source bytes.
    pub offset: u64,
    pub header_bytes: u64,
    pub payload_offset: u64,
    pub stored_bytes: u64,
    pub sync_offset: u64,
    pub record_count: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvroInspection {
    pub file_size: u64,
    pub total_rows: u64,
    pub compression: String,
    pub header_bytes: u64,
    pub sync: [u8; 16],
    pub metadata: Vec<AvroMetadata>,
    pub writer_schema: String,
    /// Schema graph; reference nodes point at named definitions without expansion.
    pub schema: Vec<AvroSchemaNode>,
    pub blocks: Vec<AvroBlock>,
    pub source_bytes: u64,
    pub(crate) header_data: Vec<u8>,
}

impl AvroInspection {
    /// Owned collection capacity, including spare capacity and struct storage;
    /// excludes allocator metadata and process RSS.
    pub fn retained_bytes(&self) -> u64 {
        size_of::<Self>() as u64
            + self.compression.capacity() as u64
            + self.writer_schema.capacity() as u64
            + self.header_data.capacity() as u64
            + (self.metadata.capacity() * size_of::<AvroMetadata>()) as u64
            + self
                .metadata
                .iter()
                .map(|m| (m.key.capacity() + m.value.capacity()) as u64)
                .sum::<u64>()
            + (self.blocks.capacity() * size_of::<AvroBlock>()) as u64
            + (self.schema.capacity() * size_of::<AvroSchemaNode>()) as u64
            + self
                .schema
                .iter()
                .map(AvroSchemaNode::owned_bytes)
                .sum::<u64>()
    }
}

// Private complete-capture consumer seam. Existing public inspect delegates
// through its original checkpoint and no-op permits; no public wrapper is added.
pub(crate) trait CaptureAdmission {
    type HeaderPermit;
    type SchemaPermit;
    fn checkpoint(&mut self) -> Result<(), String>;
    fn before_header(
        &mut self,
        file_size: u64,
        budget: &AvroOpenBudget,
    ) -> Result<Self::HeaderPermit, String>;
    fn before_schema(
        &mut self,
        input: SchemaInput<'_>,
        stats: JsonStats,
        budget: &AvroOpenBudget,
    ) -> Result<Self::SchemaPermit, String>;
}

#[derive(Clone, Copy)]
pub(crate) struct SchemaInput<'a> {
    pub writer_schema: &'a str,
    #[cfg(feature = "complete-records")]
    pub compression: &'a str,
    #[cfg(feature = "complete-records")]
    pub metadata: &'a [AvroMetadata],
    #[cfg(feature = "complete-records")]
    pub blocks: &'a [AvroBlock],
    #[cfg(feature = "complete-records")]
    pub declared_rows: u64,
}

pub(crate) struct AdmittedInspection<H, S> {
    pub inspection: AvroInspection,
    pub header_permit: H,
    pub schema_permit: S,
}

struct LegacyControl<'a> {
    checkpoint: &'a mut dyn FnMut() -> Result<(), String>,
}
impl CaptureAdmission for LegacyControl<'_> {
    type HeaderPermit = ();
    type SchemaPermit = ();
    fn checkpoint(&mut self) -> Result<(), String> {
        (self.checkpoint)()
    }
    fn before_header(&mut self, _: u64, _: &AvroOpenBudget) -> Result<(), String> {
        Ok(())
    }
    fn before_schema(
        &mut self,
        _: SchemaInput<'_>,
        _: JsonStats,
        _: &AvroOpenBudget,
    ) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum CaptureOrder {
    LegacySchemaFirst,
    #[cfg(feature = "complete-records")]
    FramingFirst,
}
impl CaptureOrder {
    fn framing_first(self) -> bool {
        match self {
            Self::LegacySchemaFirst => false,
            #[cfg(feature = "complete-records")]
            Self::FramingFirst => true,
        }
    }
}

struct Capture<'a, R, C> {
    reader: &'a mut R,
    file_size: u64,
    position: u64,
    source_bytes: u64,
    header: Vec<u8>,
    in_header: bool,
    budget: &'a AvroOpenBudget,
    control: &'a mut C,
}

impl<R: Read + Seek, C: CaptureAdmission> Capture<'_, R, C> {
    fn bytes(&mut self, length: usize) -> Result<Vec<u8>, String> {
        self.control.checkpoint()?;
        let length_u64 = u64::try_from(length).map_err(|_| "Avro read length overflow")?;
        checked_end(self.position, length_u64, self.file_size)?;
        let total = self
            .source_bytes
            .checked_add(length_u64)
            .ok_or("Avro source counter overflow")?;
        if total > self.budget.max_source_bytes {
            return Err("Avro metadata/framing exceeds the source-read byte budget".into());
        }
        if self.in_header
            && self.header.len().checked_add(length).is_none_or(|n| {
                n > self.budget.max_header_bytes || n as u64 > self.budget.max_retained_bytes
            })
        {
            return Err("Avro Header exceeds the Header byte budget".into());
        }
        let mut out = Vec::new();
        out.try_reserve_exact(length)
            .map_err(|_| "Cannot reserve bounded Avro metadata bytes")?;
        out.resize(length, 0);
        let mut at = 0;
        while at < length {
            self.control.checkpoint()?;
            let end = length.min(at + 64 * 1024);
            let n = self
                .reader
                .read(&mut out[at..end])
                .map_err(|e| format!("Cannot read Avro metadata: {e}"))?;
            if n == 0 {
                return Err("Avro source ended inside a declared metadata/framing extent".into());
            }
            self.source_bytes += n as u64;
            self.position += n as u64;
            at += n;
        }
        if self.in_header {
            self.header
                .try_reserve_exact(length)
                .map_err(|_| "Cannot reserve bounded Avro Header storage")?;
            self.header.extend_from_slice(&out);
        }
        Ok(out)
    }

    fn long(&mut self) -> Result<i64, String> {
        let mut value = 0u64;
        for shift in (0..70).step_by(7) {
            let byte = self.bytes(1)?[0];
            if shift == 63 && byte > 1 {
                return Err("Malformed Avro long: varint overflow".into());
            }
            value |= u64::from(byte & 127) << shift;
            if byte < 128 {
                return Ok((value >> 1) as i64 ^ -((value & 1) as i64));
            }
        }
        Err("Malformed Avro long: too many continuation bytes".into())
    }

    fn length(&mut self, limit: usize, description: &str) -> Result<usize, String> {
        let raw = self.long()?;
        let length = usize::try_from(raw)
            .map_err(|_| format!("Avro {description} length cannot be negative or overflow"))?;
        if length > limit {
            return Err(format!("Avro {description} exceeds its byte budget"));
        }
        Ok(length)
    }

    fn skip(&mut self, length: u64) -> Result<(), String> {
        self.control.checkpoint()?;
        let end = checked_end(self.position, length, self.file_size)?;
        self.reader
            .seek(SeekFrom::Start(end))
            .map_err(|e| format!("Cannot skip Avro stored payload: {e}"))?;
        self.position = end;
        Ok(())
    }
}

pub(crate) fn checked_end(offset: u64, length: u64, file_size: u64) -> Result<u64, String> {
    offset
        .checked_add(length)
        .filter(|&end| end <= file_size)
        .ok_or_else(|| "Avro declared extent is outside the source or overflows".into())
}

/// Capture complete OCF framing with a delivered reader, never a source path.
/// The checkpoint runs before every read/seek and during schema traversal.
/// Payload bytes are skipped; row counts come only from declared Block framing.
pub fn inspect<R: Read + Seek>(
    reader: &mut R,
    file_size: u64,
    budget: &AvroOpenBudget,
    checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<AvroInspection, String> {
    let mut control = LegacyControl { checkpoint };
    inspect_inner(
        reader,
        file_size,
        budget,
        &mut control,
        CaptureOrder::LegacySchemaFirst,
    )
    .map(|captured| {
        let _ = (captured.header_permit, captured.schema_permit);
        captured.inspection
    })
}

#[cfg(feature = "complete-records")]
pub(crate) fn inspect_admitted<R: Read + Seek, C: CaptureAdmission>(
    reader: &mut R,
    file_size: u64,
    budget: &AvroOpenBudget,
    control: &mut C,
) -> Result<AdmittedInspection<C::HeaderPermit, C::SchemaPermit>, String> {
    inspect_inner(
        reader,
        file_size,
        budget,
        control,
        CaptureOrder::FramingFirst,
    )
}

fn inspect_inner<R: Read + Seek, C: CaptureAdmission>(
    reader: &mut R,
    file_size: u64,
    budget: &AvroOpenBudget,
    control: &mut C,
    order: CaptureOrder,
) -> Result<AdmittedInspection<C::HeaderPermit, C::SchemaPermit>, String> {
    budget.validate()?;
    control.checkpoint()?;
    let header_permit = control.before_header(file_size, budget)?;
    reader
        .seek(SeekFrom::Start(0))
        .map_err(|e| format!("Cannot seek Avro Header: {e}"))?;
    let mut c = Capture {
        reader,
        file_size,
        position: 0,
        source_bytes: 0,
        header: Vec::new(),
        in_header: true,
        budget,
        control,
    };
    if c.bytes(4)? != b"Obj\x01" {
        return Err("Source is not an Avro Object Container File (Obj\\x01 magic required)".into());
    }
    let mut metadata: Vec<AvroMetadata> = Vec::new();
    let mut metadata_bytes = 0u64;
    loop {
        let count = c.long()?;
        if count == 0 {
            break;
        }
        let entries =
            usize::try_from(count.unsigned_abs()).map_err(|_| "Avro metadata count overflow")?;
        if entries > budget.max_metadata_entries.saturating_sub(metadata.len()) {
            return Err("Avro Header exceeds the metadata entry budget".into());
        }
        let block_length = if count < 0 {
            Some(c.length(budget.max_header_bytes, "metadata block")? as u64)
        } else {
            None
        };
        let start = c.position;
        for _ in 0..entries {
            let key_length = c.length(budget.max_string_bytes, "metadata key")?;
            let key = String::from_utf8(c.bytes(key_length)?)
                .map_err(|_| "Avro metadata key is not UTF-8")?;
            if metadata.iter().any(|entry| entry.key == key) {
                return Err(format!("Avro Header repeats metadata key {key}"));
            }
            let value_length = c.length(budget.max_header_bytes, "metadata value")?;
            metadata_bytes = metadata_bytes
                .checked_add((key_length + value_length + size_of::<AvroMetadata>()) as u64)
                .ok_or("Avro metadata retained size overflow")?;
            if metadata_bytes > budget.max_retained_bytes {
                return Err("Avro metadata exceeds the retained byte budget".into());
            }
            let projected_retained = metadata_bytes
                .checked_add(c.header.len() as u64)
                .and_then(|n| n.checked_add(value_length as u64))
                .and_then(|n| n.checked_add(size_of::<AvroInspection>() as u64))
                .ok_or("Avro Header retained size overflow")?;
            if projected_retained > budget.max_retained_bytes {
                return Err("Avro Header and metadata exceed the retained byte budget".into());
            }
            let value = c.bytes(value_length)?;
            reserve_one(&mut metadata)?;
            metadata.push(AvroMetadata { key, value });
        }
        if block_length.is_some_and(|length| c.position - start != length) {
            return Err(
                "Avro negative-count metadata block does not match its declared byte length".into(),
            );
        }
    }
    let sync: [u8; 16] = c
        .bytes(16)?
        .try_into()
        .map_err(|_| "Invalid Avro Header sync extent")?;
    c.in_header = false;
    let compression = match metadata.iter().find(|m| m.key == "avro.codec") {
        Some(value) => std::str::from_utf8(&value.value)
            .map_err(|_| "Avro codec metadata is not UTF-8")?
            .to_owned(),
        None => "null".to_owned(),
    };
    if !matches!(
        compression.as_str(),
        "null" | "deflate" | "snappy" | "zstandard" | "bzip2" | "xz"
    ) {
        return Err(format!(
            "Avro codec {compression:?} is unsupported; expected null, deflate, snappy, zstandard, bzip2 or xz"
        ));
    }
    let writer_schema = metadata
        .iter()
        .find(|m| m.key == "avro.schema")
        .ok_or("Avro Header has no avro.schema metadata")?;
    let base_retained = metadata_bytes
        .checked_add(c.header.capacity() as u64)
        .and_then(|n| n.checked_add(writer_schema.value.len() as u64))
        .and_then(|n| n.checked_add(compression.capacity() as u64))
        .and_then(|n| n.checked_add(size_of::<AvroInspection>() as u64))
        .ok_or("Avro Header/schema retained size overflow")?;
    if base_retained > budget.max_retained_bytes {
        return Err("Avro Header and writer schema exceed the retained byte budget".into());
    }
    let writer_schema = std::str::from_utf8(&writer_schema.value)
        .map_err(|_| "Avro writer schema is not UTF-8")?
        .to_owned();
    let mut result = AvroInspection {
        file_size,
        total_rows: 0,
        compression,
        header_bytes: c.position,
        sync,
        metadata,
        writer_schema,
        schema: Vec::new(),
        blocks: Vec::new(),
        source_bytes: 0,
        header_data: std::mem::take(&mut c.header),
    };
    if order.framing_first() {
        check_retained(&result, budget)?;
        capture_blocks(&mut c, &mut result, budget)?;
    }
    let schema_retained_limit = match order {
        CaptureOrder::LegacySchemaFirst => budget.max_retained_bytes - base_retained,
        #[cfg(feature = "complete-records")]
        CaptureOrder::FramingFirst => budget
            .max_retained_bytes
            .checked_sub(result.retained_bytes())
            .ok_or("Avro capture exceeds the retained byte budget")?,
    };
    let schema_budget = AvroOpenBudget {
        max_retained_bytes: schema_retained_limit,
        ..budget.clone()
    };
    let input = SchemaInput {
        writer_schema: &result.writer_schema,
        #[cfg(feature = "complete-records")]
        compression: &result.compression,
        #[cfg(feature = "complete-records")]
        metadata: &result.metadata,
        #[cfg(feature = "complete-records")]
        blocks: &result.blocks,
        #[cfg(feature = "complete-records")]
        declared_rows: result.total_rows,
    };
    let (schema, schema_permit) = schema::capture_admitted(input, &schema_budget, c.control)?;
    result.schema = schema;
    check_retained(&result, budget)?;
    if matches!(order, CaptureOrder::LegacySchemaFirst) {
        capture_blocks(&mut c, &mut result, budget)?;
    }
    result.source_bytes = c.source_bytes;
    c.control.checkpoint()?;
    Ok(AdmittedInspection {
        inspection: result,
        header_permit,
        schema_permit,
    })
}

fn capture_blocks<R: Read + Seek, C: CaptureAdmission>(
    c: &mut Capture<'_, R, C>,
    result: &mut AvroInspection,
    budget: &AvroOpenBudget,
) -> Result<(), String> {
    while c.position < c.file_size {
        c.control.checkpoint()?;
        if result.blocks.len() >= budget.max_blocks {
            return Err("Avro Data Block count exceeds the Block budget".into());
        }
        let offset = c.position;
        let record_count = u64::try_from(c.long()?)
            .map_err(|_| "Avro Data Block record count cannot be negative")?;
        if record_count > budget.max_records_per_block {
            return Err("Avro Data Block record count exceeds its budget".into());
        }
        result.total_rows = result
            .total_rows
            .checked_add(record_count)
            .filter(|&n| n <= budget.max_total_records)
            .ok_or("Avro declared record total exceeds its budget")?;
        let stored_bytes =
            u64::try_from(c.long()?).map_err(|_| "Avro Data Block size cannot be negative")?;
        if stored_bytes > budget.max_stored_block_bytes {
            return Err("Avro stored Data Block length exceeds its budget".into());
        }
        let payload_offset = c.position;
        let sync_offset = checked_end(payload_offset, stored_bytes, c.file_size)?;
        checked_end(sync_offset, 16, c.file_size)?;
        c.skip(stored_bytes)?;
        if c.bytes(16)?.as_slice() != result.sync {
            return Err("Avro Data Block sync marker does not match the Header".into());
        }
        let projected = result
            .retained_bytes()
            .checked_add(size_of::<AvroBlock>() as u64)
            .ok_or("Avro retained size overflow")?;
        if projected > budget.max_retained_bytes {
            return Err("Avro Block directory exceeds the retained byte budget".into());
        }
        reserve_one(&mut result.blocks)?;
        result.blocks.push(AvroBlock {
            ordinal: result.blocks.len() as u32,
            offset,
            header_bytes: payload_offset - offset,
            payload_offset,
            stored_bytes,
            sync_offset,
            record_count,
        });
        check_retained(result, budget)?;
    }
    Ok(())
}

fn check_retained(result: &AvroInspection, budget: &AvroOpenBudget) -> Result<(), String> {
    if result.retained_bytes() > budget.max_retained_bytes {
        return Err("Avro capture exceeds the retained byte budget".into());
    }
    Ok(())
}

#[cfg(test)]
mod exact_source_extent_tests {
    use super::*;

    struct NeverRead {
        reads: usize,
        seeks: usize,
    }
    impl Read for NeverRead {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            self.reads += 1;
            panic!("an out-of-source extent must refuse before read")
        }
    }
    impl Seek for NeverRead {
        fn seek(&mut self, _: SeekFrom) -> std::io::Result<u64> {
            self.seeks += 1;
            panic!("an out-of-source extent must refuse before seek")
        }
    }
    #[test]
    fn exact_source_extent_refuses_before_an_impossible_reserve_or_any_read() {
        let mut reader = NeverRead { reads: 0, seeks: 0 };
        let mut checkpoint = || Ok(());
        let mut control = LegacyControl {
            checkpoint: &mut checkpoint,
        };
        let limits = AvroOpenBudget::default();
        let exact_source = b"Obj";
        let mut capture = Capture {
            reader: &mut reader,
            file_size: exact_source.len() as u64,
            position: 0,
            source_bytes: 0,
            header: Vec::new(),
            in_header: true,
            budget: &limits,
            control: &mut control,
        };
        // Moving reserve_exact before checked_end would fail with the distinct
        // allocation error at usize::MAX instead of this original extent error.
        let error = capture.bytes(usize::MAX).unwrap_err();
        assert_eq!(
            error,
            "Avro declared extent is outside the source or overflows"
        );
        assert_eq!(
            (
                capture.position,
                capture.source_bytes,
                capture.header.capacity()
            ),
            (0, 0, 0)
        );
        drop(capture);
        assert_eq!((reader.reads, reader.seeks), (0, 0));
    }
}
