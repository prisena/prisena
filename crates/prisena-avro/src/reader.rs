use crate::AvroInspection;
use arrow_array::{RecordBatch, RecordBatchReader};
use arrow_avro::reader::{Reader, ReaderBuilder};
use arrow_schema::{ArrowError, SchemaRef};
use std::io::{self, BufReader, Chain, Cursor, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};

/// Per-scan admission. Full scans reject a declared record total beyond
/// `max_rows`; only an explicit Prefix request may return a row subset.
#[derive(Clone, Debug)]
pub struct AvroReadBudget {
    pub max_source_bytes: u64,
    pub max_stored_block_bytes: usize,
    pub max_decoded_block_bytes: usize,
    pub max_records_per_block: usize,
    pub max_collection_items: usize,
    pub max_value_bytes: usize,
    pub max_decode_values: usize,
    pub max_batch_bytes: usize,
    /// Logical expanded names/attributes, conservatively admitted at 16x for
    /// repeated metadata serialization and cloning inside Arrow construction.
    pub max_expanded_schema_bytes: usize,
    pub max_rows: usize,
    pub batch_size: usize,
}

impl Default for AvroReadBudget {
    fn default() -> Self {
        Self {
            max_source_bytes: 64 * 1024 * 1024,
            max_stored_block_bytes: 64 * 1024 * 1024,
            max_decoded_block_bytes: 64 * 1024 * 1024,
            max_records_per_block: 1_000_000,
            max_collection_items: 1_000_000,
            max_value_bytes: 1024 * 1024,
            max_decode_values: 2_000_000,
            max_batch_bytes: 64 * 1024 * 1024,
            max_expanded_schema_bytes: 4 * 1024 * 1024,
            max_rows: 1_000_000,
            batch_size: 1024,
        }
    }
}

impl AvroReadBudget {
    fn validate(&self) -> Result<(), String> {
        let cap = Self::default();
        if self.max_source_bytes == 0
            || self.max_source_bytes > cap.max_source_bytes
            || self.max_stored_block_bytes > cap.max_stored_block_bytes
            || self.max_decoded_block_bytes > cap.max_decoded_block_bytes
            || self.max_records_per_block > cap.max_records_per_block
            || self.max_collection_items > cap.max_collection_items
            || self.max_value_bytes > cap.max_value_bytes
            || self.max_decode_values > cap.max_decode_values
            || self.max_batch_bytes > cap.max_batch_bytes
            || self.max_expanded_schema_bytes > cap.max_expanded_schema_bytes
            || self.max_rows > cap.max_rows
            || self.batch_size == 0
            || self.batch_size > cap.batch_size
        {
            return Err("Avro row-read limits cannot exceed shipped ceilings; source bytes and batch size must be positive".into());
        }
        Ok(())
    }

    fn builder(&self) -> ReaderBuilder {
        ReaderBuilder::new()
            .with_batch_size(self.batch_size)
            .with_block_limits(self.max_stored_block_bytes, self.max_decoded_block_bytes)
            .with_decode_limits(
                self.max_records_per_block,
                self.max_collection_items,
                self.max_value_bytes,
            )
            .with_decode_work_limit(self.max_decode_values)
            .with_batch_memory_limit(self.max_batch_bytes)
    }
}

/// Derive only a row-decoder schema from the already bounded Header. Recursive
/// named schemas and unsupported Arrow mappings remain inspectable on Open;
/// their row capability fails here with the decoder's actual reason.
pub fn arrow_schema(inspection: &AvroInspection) -> Result<SchemaRef, String> {
    ensure_row_schema(inspection, &AvroReadBudget::default())?;
    AvroReadBudget::default()
        .builder()
        .build(Cursor::new(&inspection.header_data))
        .map(|reader| reader.schema())
        .map_err(|e| format!("Avro row decoding is unavailable for this writer schema: {e}"))
}

struct BoundedRead<R, F> {
    reader: R,
    delivered: u64,
    limit: u64,
    source_size: u64,
    checkpoint: Arc<Mutex<F>>,
}

impl<R: Read, F: FnMut() -> Result<(), String>> Read for BoundedRead<R, F> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        check_shared(&self.checkpoint).map_err(io::Error::other)?;
        if self.delivered == self.source_size {
            return Ok(0);
        }
        let remaining = (self.limit - self.delivered).min(self.source_size - self.delivered);
        if remaining == 0 {
            return Err(io::Error::other(
                "Avro row scan exceeds its source-read byte budget",
            ));
        }
        let length = out
            .len()
            .min(usize::try_from(remaining).unwrap_or(usize::MAX))
            .min(64 * 1024);
        let n = self.reader.read(&mut out[..length])?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Avro row source ended before its inspected size",
            ));
        }
        self.delivered += n as u64;
        Ok(n)
    }
}

type Input<R, F> = BufReader<Chain<Cursor<Vec<u8>>, BoundedRead<R, F>>>;

/// Fresh checked producer for one Preview prefix or full Query scan. Dropping
/// this iterator releases its delivered reader; there is no task, path reopen,
/// payload refetch or global producer state in this leaf.
pub struct AvroBatchReader<R: Read, F: FnMut() -> Result<(), String>> {
    reader: Reader<Input<R, F>>,
    remaining_rows: usize,
    expected_rows: usize,
    prefix: bool,
    emitted_rows: usize,
    finished: bool,
}

impl<R: Read, F: FnMut() -> Result<(), String>> Iterator for AvroBatchReader<R, F> {
    type Item = Result<RecordBatch, ArrowError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        if self.prefix && self.remaining_rows == 0 {
            self.finished = true;
            return None;
        }
        match self.reader.next() {
            Some(Ok(batch)) => {
                if batch.num_rows() > self.remaining_rows && !self.prefix {
                    self.finished = true;
                    return Some(Err(ArrowError::ParseError(
                        "Avro decoded rows exceed the admitted record count".into(),
                    )));
                }
                let rows = batch.num_rows().min(self.remaining_rows);
                self.remaining_rows -= rows;
                self.emitted_rows += rows;
                Some(Ok(if rows == batch.num_rows() {
                    batch
                } else {
                    batch.slice(0, rows)
                }))
            }
            Some(Err(error)) => {
                self.finished = true;
                Some(Err(error))
            }
            None => {
                self.finished = true;
                if !self.prefix && self.emitted_rows != self.expected_rows {
                    Some(Err(ArrowError::ParseError(
                        "Avro decoded record total differs from admitted Block framing".into(),
                    )))
                } else {
                    None
                }
            }
        }
    }
}

impl<R: Read, F: FnMut() -> Result<(), String>> RecordBatchReader for AvroBatchReader<R, F> {
    fn schema(&self) -> SchemaRef {
        self.reader.schema()
    }
}

/// Construct a checked producer over a delivered source. `row_limit = None`
/// requests the complete source and enforces `max_rows` without truncation.
/// `Some(n)` explicitly requests at most the first n rows (Preview only).
/// The captured Header is compared byte-for-byte with the delivered source
/// before rebuilding its decoder; the Host still owns revision validation.
pub fn read_batches<R, F>(
    mut source: R,
    inspection: &AvroInspection,
    budget: AvroReadBudget,
    row_limit: Option<usize>,
    mut checkpoint: F,
) -> Result<AvroBatchReader<R, F>, String>
where
    R: Read + Seek,
    F: FnMut() -> Result<(), String> + Send + 'static,
{
    budget.validate()?;
    ensure_row_schema(inspection, &budget)?;
    checkpoint()?;
    source
        .seek(SeekFrom::Start(0))
        .map_err(|e| format!("Cannot seek Avro row source: {e}"))?;
    if row_limit.is_none() && inspection.total_rows > budget.max_rows as u64 {
        return Err("Avro full scan exceeds its admitted total record budget".into());
    }
    if row_limit.is_some_and(|limit| limit > budget.max_rows) {
        return Err("Avro Preview row limit exceeds its admitted record budget".into());
    }
    let checkpoint = Arc::new(Mutex::new(checkpoint));
    let decode_checkpoint = Arc::clone(&checkpoint);
    let mut source = BoundedRead {
        reader: source,
        delivered: 0,
        limit: budget.max_source_bytes,
        source_size: inspection.file_size,
        checkpoint,
    };
    let mut header = Vec::new();
    header
        .try_reserve_exact(inspection.header_data.len())
        .map_err(|_| "Cannot reserve bounded Avro row Header")?;
    header.resize(inspection.header_data.len(), 0);
    source
        .read_exact(&mut header)
        .map_err(|e| format!("Cannot verify Avro row Header: {e}"))?;
    if header != inspection.header_data {
        return Err("Avro Header changed since inspection; reopen the source".into());
    }
    // Replay only the verified bounded Header into the decoder, then continue
    // the same reader at the first Block. No unadmitted Header is materialized.
    let input = BufReader::with_capacity(8 * 1024, Cursor::new(header).chain(source));
    let mut builder = budget.builder();
    if let Some(limit) = row_limit {
        builder = builder.with_record_limit(limit);
    }
    let reader = builder
        .with_decode_checkpoint(move || check_shared(&decode_checkpoint))
        .build(input)
        .map_err(|e| format!("Avro row decoding is unavailable for this writer schema: {e}"))?;
    let expected_rows = usize::try_from(inspection.total_rows)
        .map_err(|_| "Avro record total exceeds platform range")?;
    let remaining_rows = row_limit.unwrap_or(expected_rows).min(expected_rows);
    Ok(AvroBatchReader {
        reader,
        remaining_rows,
        expected_rows,
        prefix: row_limit.is_some(),
        emitted_rows: 0,
        finished: false,
    })
}

// Named references can expand a small schema graph exponentially when Arrow
// constructs per-field builders. Admit the expanded traversal before invoking
// the dependency; keep cycles and oversized fixed widths as Open-only evidence.
fn ensure_row_schema(inspection: &AvroInspection, budget: &AvroReadBudget) -> Result<(), String> {
    if inspection.schema.first().is_none_or(|n| n.kind != "record") {
        return Err(
            "Avro row decoding requires a top-level record schema; this schema remains inspectable"
                .into(),
        );
    }
    fn visit(
        id: u32,
        inspection: &AvroInspection,
        budget: &AvroReadBudget,
        stack: &mut Vec<u32>,
        nodes: &mut usize,
        bytes: &mut usize,
    ) -> Result<(), String> {
        if stack.contains(&id) {
            return Err("Avro recursive named schemas remain inspectable but cannot be expanded into finite Arrow arrays".into());
        }
        *nodes += 1;
        if *nodes > 4096 || stack.len() >= 32 {
            return Err(
                "Avro expanded row schema exceeds its 4096-node/depth-32 admission budget".into(),
            );
        }
        let node = inspection
            .schema
            .get(id as usize)
            .ok_or("Avro schema reference is outside its captured graph")?;
        let logical_bytes = node.name.len()
            + node.path.len()
            + node.full_name.as_ref().map_or(0, String::len)
            + node.logical_type.as_ref().map_or(0, String::len)
            + node
                .attributes
                .iter()
                .map(|(key, value)| key.len() + value.len())
                .sum::<usize>();
        *bytes = bytes
            .checked_add(logical_bytes)
            .filter(|&n| n <= budget.max_expanded_schema_bytes)
            .ok_or("Avro expanded row schema metadata exceeds its byte admission budget")?;
        if node.kind == "fixed" {
            let size = node
                .attributes
                .iter()
                .find(|(k, _)| k == "size")
                .and_then(|(_, v)| v.parse::<u64>().ok())
                .ok_or("Avro fixed schema has no admitted integer size")?;
            if size > budget.max_value_bytes as u64 {
                return Err("Avro fixed width exceeds the row reader's value-byte budget; schema inspection remains available".into());
            }
        }
        stack.push(id);
        if let Some(target) = node.reference {
            visit(target, inspection, budget, stack, nodes, bytes)?;
        }
        for &child in &node.children {
            visit(child, inspection, budget, stack, nodes, bytes)?;
        }
        stack.pop();
        Ok(())
    }
    visit(0, inspection, budget, &mut Vec::new(), &mut 0, &mut 0)
}

fn check_shared<F: FnMut() -> Result<(), String>>(
    checkpoint: &Arc<Mutex<F>>,
) -> Result<(), String> {
    checkpoint
        .lock()
        .map_err(|_| "Avro checkpoint lock was poisoned".to_string())?()
}

/// Decode a captured Data Block's stored payload for a derived Bytes view.
/// No record boundaries are inferred. The adapter supplies revision-checked
/// payload bytes from the captured extent, and retains no decoded block cache.
pub fn decode_block_payload(
    inspection: &AvroInspection,
    stored: &[u8],
    budget: &AvroReadBudget,
    checkpoint: impl Fn() -> Result<(), String> + Send + Sync + 'static,
) -> Result<Vec<u8>, String> {
    use arrow_avro::compression::CompressionCodec;
    budget.validate()?;
    checkpoint()?;
    if stored.len() > budget.max_stored_block_bytes {
        return Err("Avro stored Data Block exceeds its byte-read budget".into());
    }
    let codec = match inspection.compression.as_str() {
        "null" => None,
        "deflate" => Some(CompressionCodec::Deflate),
        "snappy" => Some(CompressionCodec::Snappy),
        "zstandard" => Some(CompressionCodec::ZStandard),
        "bzip2" => Some(CompressionCodec::Bzip2),
        "xz" => Some(CompressionCodec::Xz),
        _ => return Err("Avro Data Block codec is unsupported".into()),
    };
    match codec {
        Some(codec) => codec
            .decompress_block(stored, budget.max_decoded_block_bytes, checkpoint)
            .map_err(|error| format!("Cannot decode bounded Avro Data Block payload: {error}")),
        None => {
            if stored.len() > budget.max_decoded_block_bytes {
                return Err("Avro decoded Data Block exceeds its byte-read budget".into());
            }
            Ok(stored.to_vec())
        }
    }
}
