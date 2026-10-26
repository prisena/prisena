//! Bounded retention of tabular result rows as Arrow record batches.
//!
//! A result travels to the WebView as one Arrow IPC stream (ADR-0155), so its
//! bounds are measured on that encoding rather than on a display rendering:
//!
//! - at most `rows` rows are retained;
//! - top-level string and binary cells longer than `cell_characters`
//!   (characters for strings, bytes for binary) are truncated, and every
//!   truncated cell is counted so the bound stays explicit evidence;
//! - the encoded stream (schema, retained batches and end-of-stream marker)
//!   never exceeds `bytes`. Each batch is measured by encoding it through a
//!   fresh IPC writer, which re-emits dictionaries per batch and therefore
//!   never under-estimates the final single-writer stream.
//!
//! Rows beyond a bound are dropped from the end; retained values are never
//! rewritten besides the declared cell truncation.

use std::io::{self, Write};
use std::sync::Arc;

use datafusion::arrow::array::{
    Array, ArrayRef, BinaryArray, BinaryViewArray, LargeBinaryArray, LargeStringArray, StringArray,
    StringViewArray,
};
use datafusion::arrow::datatypes::{DataType, Schema, SchemaRef};
use datafusion::arrow::ipc::writer::StreamWriter;
use datafusion::arrow::record_batch::RecordBatch;

/// The bounds one tabular result is retained under.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TabularRetention {
    pub rows: usize,
    pub cell_characters: usize,
    /// Encoded Arrow IPC stream bytes the retained rows may occupy.
    pub bytes: u64,
}

/// Rows retained under a [`TabularRetention`], in source order.
#[derive(Debug)]
pub struct RetainedRows {
    pub schema: SchemaRef,
    pub batches: Vec<RecordBatch>,
    /// Measured stream size of each retained batch (dictionaries included).
    batch_bytes: Vec<u64>,
    /// Stream size of the schema message plus the end-of-stream marker.
    schema_bytes: u64,
    pub rows: u64,
    pub truncated_cells: u64,
    /// More rows were offered than the row bound admits.
    pub row_limited: bool,
    /// Rows were dropped because the encoded stream would exceed its bound.
    pub byte_limited: bool,
}

impl RetainedRows {
    /// Upper bound of the encoded stream: never smaller than [`Self::encode`].
    pub fn encoded_bytes(&self) -> u64 {
        self.schema_bytes
            .saturating_add(self.batch_bytes.iter().sum::<u64>())
    }

    /// Stream bytes of the schema and end-of-stream marker alone.
    pub fn schema_bytes(&self) -> u64 {
        self.schema_bytes
    }

    /// Drop trailing rows until the encoded stream fits `bytes`. Returns
    /// `false` when even the schema alone does not fit.
    pub fn trim_to(&mut self, bytes: u64) -> Result<bool, String> {
        if self.schema_bytes > bytes {
            self.batches.clear();
            self.batch_bytes.clear();
            if self.rows > 0 {
                self.byte_limited = true;
            }
            self.rows = 0;
            return Ok(false);
        }
        while self.encoded_bytes() > bytes {
            let (Some(batch), Some(measured)) = (self.batches.pop(), self.batch_bytes.pop()) else {
                break;
            };
            self.byte_limited = true;
            self.rows = self.rows.saturating_sub(batch.num_rows() as u64);
            let remaining = bytes.saturating_sub(self.encoded_bytes());
            if measured > remaining
                && let Some((prefix, prefix_bytes)) =
                    largest_fitting_prefix(&self.schema, &batch, remaining)?
            {
                self.rows = self.rows.saturating_add(prefix.num_rows() as u64);
                self.batches.push(prefix);
                self.batch_bytes.push(prefix_bytes);
                break;
            }
        }
        Ok(true)
    }

    /// The canonical Arrow IPC stream of the retained rows.
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        encode_ipc_stream(&self.schema, &self.batches)
    }

    /// Write the same canonical IPC stream directly to an already funded sink.
    /// The sink owns output storage; retained Arrow/source aliases remain live
    /// independently until encoding and the caller's source cleanup complete.
    pub fn encode_to(&self, sink: &mut impl Write) -> Result<(), String> {
        write_ipc_stream(&self.schema, &self.batches, sink)
    }
}

/// Retains offered batches under [`TabularRetention`].
pub struct RowRetainer {
    limits: TabularRetention,
    retained: RetainedRows,
    closed: bool,
}

impl RowRetainer {
    pub fn new(schema: SchemaRef, limits: TabularRetention) -> Result<Self, String> {
        let schema_bytes = schema_stream_bytes(&schema)?;
        Ok(Self {
            limits: TabularRetention {
                cell_characters: limits.cell_characters.max(1),
                ..limits
            },
            retained: RetainedRows {
                schema,
                batches: Vec::new(),
                batch_bytes: Vec::new(),
                schema_bytes,
                rows: 0,
                truncated_cells: 0,
                row_limited: false,
                byte_limited: false,
            },
            closed: false,
        })
    }

    /// Whether a further offered row could still be retained.
    pub fn accepting(&self) -> bool {
        !self.closed
    }

    /// Offer the next batch in source order. Rows past a bound are dropped
    /// and every later offer only records that the bound was reached.
    pub fn offer(&mut self, batch: &RecordBatch) -> Result<(), String> {
        if batch.num_rows() == 0 {
            return Ok(());
        }
        if self.closed {
            if !self.retained.byte_limited {
                self.retained.row_limited = true;
            }
            return Ok(());
        }
        let retained_rows = usize::try_from(self.retained.rows).unwrap_or(usize::MAX);
        let remaining_rows = self.limits.rows.saturating_sub(retained_rows);
        if remaining_rows == 0 {
            self.retained.row_limited = true;
            self.closed = true;
            return Ok(());
        }
        let candidate = if batch.num_rows() > remaining_rows {
            self.retained.row_limited = true;
            batch.slice(0, remaining_rows)
        } else {
            batch.clone()
        };
        let (candidate, truncated) = truncate_cells(&candidate, self.limits.cell_characters)?;
        let remaining_bytes = self
            .limits
            .bytes
            .saturating_sub(self.retained.encoded_bytes());
        let measured = batch_stream_bytes(&self.retained.schema, &candidate)?;
        let (kept, kept_bytes, fits) = if measured <= remaining_bytes {
            (Some(candidate), measured, true)
        } else {
            match largest_fitting_prefix(&self.retained.schema, &candidate, remaining_bytes)? {
                Some((prefix, bytes)) => (Some(prefix), bytes, false),
                None => (None, 0, false),
            }
        };
        if let Some(kept) = kept {
            self.retained.truncated_cells = self
                .retained
                .truncated_cells
                .saturating_add(count_truncated(&kept, &truncated));
            self.retained.rows = self.retained.rows.saturating_add(kept.num_rows() as u64);
            self.retained.batches.push(kept);
            self.retained.batch_bytes.push(kept_bytes);
        }
        if !fits {
            self.retained.byte_limited = true;
            self.closed = true;
        } else if self.retained.row_limited
            || usize::try_from(self.retained.rows).unwrap_or(usize::MAX) >= self.limits.rows
        {
            self.closed = true;
        }
        Ok(())
    }

    pub fn finish(self) -> RetainedRows {
        self.retained
    }
}

/// Encode `batches` as one Arrow IPC stream with default write options.
pub fn encode_ipc_stream(schema: &SchemaRef, batches: &[RecordBatch]) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    write_ipc_stream(schema, batches, &mut bytes)?;
    Ok(bytes)
}

/// Encode once into the caller's existing sink, with the same Arrow options.
/// No output Vec is constructed here. This utility grants no scratch credit:
/// a native caller must prepay its input/retention/IPC scratch on the original
/// account; existing central Query callers retain their framework accounting.
pub fn write_ipc_stream(
    schema: &SchemaRef,
    batches: &[RecordBatch],
    sink: &mut impl Write,
) -> Result<(), String> {
    let mut writer = StreamWriter::try_new(sink, schema.as_ref())
        .map_err(|error| format!("Could not start the Arrow IPC stream: {error}"))?;
    for batch in batches {
        writer
            .write(batch)
            .map_err(|error| format!("Could not encode an Arrow record batch: {error}"))?;
    }
    writer
        .finish()
        .map_err(|error| format!("Could not finish the Arrow IPC stream: {error}"))
}

/// An empty stream with no columns, for a tabular payload that has no rows
/// to describe (for example an unavailable Preview).
pub fn empty_ipc_stream() -> Result<Vec<u8>, String> {
    encode_ipc_stream(&Arc::new(Schema::empty()), &[])
}

/// Counts bytes without keeping them.
#[derive(Default)]
struct CountingSink(u64);

impl Write for CountingSink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self.0.saturating_add(bytes.len() as u64);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn schema_stream_bytes(schema: &SchemaRef) -> Result<u64, String> {
    let mut writer = StreamWriter::try_new(CountingSink::default(), schema.as_ref())
        .map_err(|error| format!("Could not measure the Arrow schema: {error}"))?;
    writer
        .finish()
        .map_err(|error| format!("Could not measure the Arrow schema: {error}"))?;
    Ok(writer.get_mut().0)
}

/// Stream bytes one batch adds to a stream of `schema`, dictionaries included.
fn batch_stream_bytes(schema: &SchemaRef, batch: &RecordBatch) -> Result<u64, String> {
    let mut writer = StreamWriter::try_new(CountingSink::default(), schema.as_ref())
        .map_err(|error| format!("Could not measure an Arrow record batch: {error}"))?;
    let after_schema = writer.get_mut().0;
    writer
        .write(batch)
        .map_err(|error| format!("Could not measure an Arrow record batch: {error}"))?;
    Ok(writer.get_mut().0.saturating_sub(after_schema))
}

/// The longest non-empty prefix of `batch` whose encoding fits `bytes`.
fn largest_fitting_prefix(
    schema: &SchemaRef,
    batch: &RecordBatch,
    bytes: u64,
) -> Result<Option<(RecordBatch, u64)>, String> {
    let (mut low, mut high) = (0_usize, batch.num_rows());
    let mut best = None;
    while low < high {
        let middle = low + (high - low).div_ceil(2);
        let prefix = batch.slice(0, middle);
        let measured = batch_stream_bytes(schema, &prefix)?;
        if measured <= bytes {
            best = Some((prefix, measured));
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    Ok(best)
}

/// Per-column truncation marks of one batch: for each column either nothing
/// was truncated or the row indices whose cell was.
type TruncatedCells = Vec<Vec<usize>>;

fn count_truncated(kept: &RecordBatch, truncated: &TruncatedCells) -> u64 {
    truncated
        .iter()
        .map(|rows| rows.iter().filter(|row| **row < kept.num_rows()).count() as u64)
        .sum()
}

/// Truncate top-level string cells to `limit` characters and binary cells to
/// `limit` bytes. Columns without an over-long cell are kept as they are.
fn truncate_cells(
    batch: &RecordBatch,
    limit: usize,
) -> Result<(RecordBatch, TruncatedCells), String> {
    let mut columns = Vec::with_capacity(batch.num_columns());
    let mut marks = Vec::with_capacity(batch.num_columns());
    let mut changed = false;
    for column in batch.columns() {
        let (array, rows) = truncate_column(column, limit);
        changed |= !rows.is_empty();
        columns.push(array.unwrap_or_else(|| Arc::clone(column)));
        marks.push(rows);
    }
    if !changed {
        return Ok((batch.clone(), marks));
    }
    let batch = RecordBatch::try_new(batch.schema(), columns)
        .map_err(|error| format!("Could not rebuild a truncated Arrow record batch: {error}"))?;
    Ok((batch, marks))
}

fn truncate_column(column: &ArrayRef, limit: usize) -> (Option<ArrayRef>, Vec<usize>) {
    fn text(value: &str, limit: usize) -> Option<&str> {
        if value.len() <= limit {
            return None;
        }
        value
            .char_indices()
            .nth(limit)
            .map(|(boundary, _)| &value[..boundary])
    }
    fn bytes(value: &[u8], limit: usize) -> Option<&[u8]> {
        (value.len() > limit).then(|| &value[..limit])
    }
    macro_rules! truncate_as {
        ($array:ty, $cut:ident) => {{
            let array = column
                .as_any()
                .downcast_ref::<$array>()
                .expect("the data type names the array");
            let rows = array
                .iter()
                .enumerate()
                .filter_map(|(row, value)| value.and_then(|value| $cut(value, limit)).map(|_| row))
                .collect::<Vec<_>>();
            if rows.is_empty() {
                return (None, rows);
            }
            let rebuilt = array
                .iter()
                .map(|value| value.map(|value| $cut(value, limit).unwrap_or(value)))
                .collect::<$array>();
            (Some(Arc::new(rebuilt) as ArrayRef), rows)
        }};
    }
    match column.data_type() {
        DataType::Utf8 => truncate_as!(StringArray, text),
        DataType::LargeUtf8 => truncate_as!(LargeStringArray, text),
        DataType::Utf8View => truncate_as!(StringViewArray, text),
        DataType::Binary => truncate_as!(BinaryArray, bytes),
        DataType::LargeBinary => truncate_as!(LargeBinaryArray, bytes),
        DataType::BinaryView => truncate_as!(BinaryViewArray, bytes),
        _ => (None, Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use datafusion::arrow::array::{Int64Array, StringArray};
    use datafusion::arrow::datatypes::Field;
    use datafusion::arrow::ipc::reader::StreamReader;

    use super::*;

    #[test]
    fn direct_ipc_sink_matches_vec_bytes_and_reports_writer_refusal() {
        let schema = Arc::new(Schema::new(vec![Field::new("n", DataType::Int64, false)]));
        let batch = RecordBatch::try_new(
            schema.clone(),
            vec![Arc::new(Int64Array::from(vec![1, 2, 3]))],
        )
        .unwrap();
        let expected = encode_ipc_stream(&schema, std::slice::from_ref(&batch)).unwrap();
        let mut actual = Vec::new();
        write_ipc_stream(&schema, &[batch], &mut actual).unwrap();
        assert_eq!(actual, expected);
        struct Refuse;
        impl Write for Refuse {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::from(io::ErrorKind::WriteZero))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        assert!(write_ipc_stream(&schema, &[], &mut Refuse).is_err());
    }

    fn batch(rows: std::ops::Range<i64>, text: impl Fn(i64) -> String) -> RecordBatch {
        let schema = Arc::new(Schema::new(vec![
            Field::new("id", DataType::Int64, false),
            Field::new("text", DataType::Utf8, true),
        ]));
        RecordBatch::try_new(
            schema,
            vec![
                Arc::new(Int64Array::from(rows.clone().collect::<Vec<_>>())),
                Arc::new(StringArray::from(rows.map(text).collect::<Vec<_>>())),
            ],
        )
        .unwrap()
    }

    fn decode(bytes: &[u8]) -> Vec<RecordBatch> {
        StreamReader::try_new(std::io::Cursor::new(bytes), None)
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    }

    #[test]
    fn row_bound_keeps_a_prefix_and_reports_the_limit() {
        let first = batch(0..10, |row| format!("row-{row}"));
        let mut retainer = RowRetainer::new(
            first.schema(),
            TabularRetention {
                rows: 15,
                cell_characters: 64,
                bytes: 1 << 20,
            },
        )
        .unwrap();
        retainer.offer(&first).unwrap();
        assert!(retainer.accepting());
        retainer
            .offer(&batch(10..20, |row| format!("row-{row}")))
            .unwrap();
        assert!(!retainer.accepting());
        retainer
            .offer(&batch(20..30, |row| format!("row-{row}")))
            .unwrap();
        let retained = retainer.finish();
        assert_eq!(retained.rows, 15);
        assert!(retained.row_limited);
        assert!(!retained.byte_limited);
        let decoded = decode(&retained.encode().unwrap());
        assert_eq!(decoded.iter().map(RecordBatch::num_rows).sum::<usize>(), 15);
        assert!(retained.encoded_bytes() >= retained.encode().unwrap().len() as u64);
    }

    #[test]
    fn byte_bound_is_measured_on_the_encoded_stream() {
        let wide = batch(0..1_000, |row| format!("{row:0>200}"));
        let unbounded = {
            let mut retainer = RowRetainer::new(
                wide.schema(),
                TabularRetention {
                    rows: usize::MAX,
                    cell_characters: 4_096,
                    bytes: u64::MAX,
                },
            )
            .unwrap();
            retainer.offer(&wide).unwrap();
            retainer.finish()
        };
        let budget = unbounded.encoded_bytes() / 3;
        let mut retainer = RowRetainer::new(
            wide.schema(),
            TabularRetention {
                rows: usize::MAX,
                cell_characters: 4_096,
                bytes: budget,
            },
        )
        .unwrap();
        retainer.offer(&wide).unwrap();
        assert!(!retainer.accepting());
        let retained = retainer.finish();
        assert!(retained.byte_limited);
        assert!(!retained.row_limited);
        assert!(retained.rows > 0 && retained.rows < 1_000);
        let encoded = retained.encode().unwrap();
        assert!(encoded.len() as u64 <= budget);
        assert_eq!(
            decode(&encoded)
                .iter()
                .map(RecordBatch::num_rows)
                .sum::<usize>() as u64,
            retained.rows
        );
    }

    #[test]
    fn trimming_drops_trailing_rows_until_the_stream_fits() {
        let mut retainer = RowRetainer::new(
            batch(0..1, |_| String::new()).schema(),
            TabularRetention {
                rows: usize::MAX,
                cell_characters: 4_096,
                bytes: u64::MAX,
            },
        )
        .unwrap();
        for start in (0..500).step_by(100) {
            retainer
                .offer(&batch(start..start + 100, |row| format!("{row:0>64}")))
                .unwrap();
        }
        let mut retained = retainer.finish();
        let budget = retained.encoded_bytes() / 2;
        assert!(retained.trim_to(budget).unwrap());
        assert!(retained.byte_limited);
        assert!(retained.encode().unwrap().len() as u64 <= budget);
        assert!(retained.rows > 0 && retained.rows < 500);
        assert!(!retained.trim_to(retained.schema_bytes() - 1).unwrap());
        assert_eq!(retained.rows, 0);
    }

    #[test]
    fn long_cells_are_truncated_and_counted() {
        let rows = batch(0..3, |row| "é".repeat(if row == 1 { 10 } else { 3 }));
        let mut retainer = RowRetainer::new(
            rows.schema(),
            TabularRetention {
                rows: 10,
                cell_characters: 4,
                bytes: 1 << 20,
            },
        )
        .unwrap();
        retainer.offer(&rows).unwrap();
        let retained = retainer.finish();
        assert_eq!(retained.truncated_cells, 1);
        let decoded = decode(&retained.encode().unwrap());
        let text = decoded[0]
            .column(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        assert_eq!(text.value(0), "ééé");
        assert_eq!(text.value(1), "éééé");
    }

    #[test]
    fn an_empty_stream_decodes_to_no_columns() {
        let decoded =
            StreamReader::try_new(std::io::Cursor::new(empty_ipc_stream().unwrap()), None).unwrap();
        assert_eq!(decoded.schema().fields().len(), 0);
    }
}
