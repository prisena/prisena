//! The single fixed `csv-standard-v1` interpretation contract.
//!
//! The contract fixes UTF-8 with at most one leading BOM, double-quote
//! quoting with a doubled-quote escape, a required unique non-empty Header,
//! no comments, strict record width and one external CRLF-or-LF style. The
//! delimiter is the one dialect fact it detects ([`detect_csv_dialect`]) from
//! a bounded prefix among comma, tab, semicolon and pipe; comma when none of
//! them is consistent. [`infer`] classifies each column's values for a typed
//! query schema without changing the validated interpretation.

pub mod infer;
mod open_budget;

pub use open_budget::CsvOpenBudget;

use std::collections::BTreeSet;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use arrow_array::{ArrayRef, RecordBatch, StringArray};
use arrow_schema::{ArrowError, DataType, Field, Schema, SchemaRef};
use prisena_capture::{CaptureRuntime, RetainedAudit};
use prisena_model::CommandResult;
use serde::Serialize;

pub const CSV_CONTRACT_ID: &str = "csv-standard-v1";

/// Select a fixed explanation for a typed decoder error that may carry rows.
pub fn row_decode_detail(error: &ArrowError) -> &'static str {
    match error {
        ArrowError::CsvError(_) | ArrowError::ParseError(_) => "A CSV record could not be parsed",
        ArrowError::IoError(_, _) => "The CSV decoder could not read a record",
        _ => "The CSV decoder could not produce a batch",
    }
}

/// Delimiters the contract detects, in tie-breaking order.
pub const DELIMITER_CANDIDATES: [u8; 4] = *b",\t;|";
/// Bytes of the source prefix the delimiter is detected from.
pub const DIALECT_SAMPLE_BYTES: usize = 64 * 1024;
/// Records of that prefix the delimiter is detected from.
pub const DIALECT_SAMPLE_RECORDS: usize = 32;

/// The one dialect fact `csv-standard-v1` detects: its field delimiter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CsvDialect {
    pub delimiter: u8,
}

impl CsvDialect {
    pub const COMMA: Self = Self { delimiter: b',' };

    /// The delimiter as the contract records it (the character itself).
    pub fn delimiter_text(self) -> &'static str {
        match self.delimiter {
            b'\t' => "\t",
            b';' => ";",
            b'|' => "|",
            _ => ",",
        }
    }

    /// The delimiter's name, for a reader.
    pub fn delimiter_name(self) -> &'static str {
        match self.delimiter {
            b'\t' => "tab",
            b';' => "semicolon",
            b'|' => "pipe",
            _ => "comma",
        }
    }
}

/// Detect the delimiter from at most [`DIALECT_SAMPLE_BYTES`] and
/// [`DIALECT_SAMPLE_RECORDS`] of the source (after any BOM).
///
/// A candidate qualifies when every sampled record has the same width and
/// that width is at least two; the widest qualifying candidate wins, ties go
/// to `preferred` (a `.tsv` source prefers tab) and then to candidate order.
/// When nothing qualifies — a one-column source, say — the delimiter is comma.
/// A record cut by the prefix bound is not sampled.
pub fn detect_csv_dialect(prefix: &[u8], preferred: Option<u8>) -> CsvDialect {
    let truncated = prefix.len() > DIALECT_SAMPLE_BYTES;
    let sample = &prefix[..prefix.len().min(DIALECT_SAMPLE_BYTES)];
    let mut best: Option<(usize, bool, usize, u8)> = None;
    for (order, &delimiter) in DELIMITER_CANDIDATES.iter().enumerate() {
        let Some(width) = consistent_width(sample, delimiter, truncated) else {
            continue;
        };
        // Wider first, then the preferred delimiter, then candidate order.
        let rank = (
            width,
            preferred == Some(delimiter),
            usize::MAX - order,
            delimiter,
        );
        if best.is_none_or(|current| rank > current) {
            best = Some(rank);
        }
    }
    best.map_or(CsvDialect::COMMA, |(_, _, _, delimiter)| CsvDialect {
        delimiter,
    })
}

/// The Header record of a source body (after any BOM) in `dialect`, or
/// `None` when it cannot be read; the validating scan reports why.
pub fn read_header(body: &[u8], dialect: CsvDialect) -> Option<Vec<String>> {
    csv::ReaderBuilder::new()
        .has_headers(true)
        .delimiter(dialect.delimiter)
        .from_reader(body)
        .headers()
        .ok()
        .map(|header| header.iter().map(str::to_owned).collect())
}

fn consistent_width(sample: &[u8], delimiter: u8, truncated: bool) -> Option<usize> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(sample);
    let mut widths = Vec::new();
    for record in reader.byte_records().take(DIALECT_SAMPLE_RECORDS + 1) {
        widths.push(record.ok()?.len());
    }
    // The last record of a cut prefix may itself be cut; the bound itself
    // may also have admitted one record past the sample.
    if truncated || widths.len() > DIALECT_SAMPLE_RECORDS {
        widths.pop();
    }
    let first = *widths.first()?;
    (first >= 2 && widths.iter().all(|width| *width == first)).then_some(first)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvReadContract {
    pub contract_id: &'static str,
    pub encoding: &'static str,
    pub delimiter: &'static str,
    pub quote: &'static str,
    pub escape: &'static str,
    pub header: &'static str,
    pub comments: &'static str,
    pub empty_field: &'static str,
    pub schema: &'static str,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvOverview {
    pub source_bytes: u64,
    pub row_count: u64,
    pub column_count: usize,
    pub bom: &'static str,
    pub record_ending: &'static str,
    pub contract: CsvReadContract,
    pub fields: Vec<String>,
}

#[derive(Clone)]
pub struct CsvSubject {
    overview: CsvOverview,
    schema: SchemaRef,
    retained_bytes: u64,
}

impl CsvSubject {
    pub fn overview(&self) -> &CsvOverview {
        &self.overview
    }

    pub fn schema(&self) -> SchemaRef {
        Arc::clone(&self.schema)
    }

    pub fn retained_bytes(&self) -> u64 {
        self.retained_bytes
    }
}

pub struct StagedCsvOpen {
    pub subject: CsvSubject,
    pub retained_audit: RetainedAudit,
}

pub async fn stage_csv_open(
    path: &Path,
    policy: &CsvOpenBudget,
    runtime: &CaptureRuntime,
) -> CommandResult<StagedCsvOpen> {
    let source_bytes = tokio::fs::metadata(path)
        .await
        .map_err(|error| format!("Could not inspect CSV source: {error}"))?
        .len();
    let path = path.to_owned();
    let policy = policy.clone();
    stage_csv_reader_factory(source_bytes, &policy, runtime, move || {
        let mut file = std::fs::File::open(path)
            .map_err(|error| format!("Could not open CSV source: {error}"))?;
        let mut prefix = [0_u8; 4];
        let read = file
            .read(&mut prefix)
            .map_err(|error| format!("Could not read CSV prefix: {error}"))?;
        let (offset, bom) = csv_bom(&prefix[..read])?;
        file.seek(SeekFrom::Start(offset))
            .map_err(|error| format!("Could not seek CSV source: {error}"))?;
        Ok((file, bom))
    })
    .await
}

pub async fn stage_csv_bytes(
    bytes: Vec<u8>,
    policy: &CsvOpenBudget,
    runtime: &CaptureRuntime,
) -> CommandResult<StagedCsvOpen> {
    let source_bytes = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    stage_csv_reader_factory(source_bytes, policy, runtime, move || {
        let (offset, bom) = csv_bom(bytes.get(..4).unwrap_or(&bytes))?;
        let offset = usize::try_from(offset).map_err(|_| "CSV BOM offset overflowed")?;
        Ok((
            std::io::Cursor::new(bytes).with_position(offset as u64),
            bom,
        ))
    })
    .await
}

/// Validate and retain one complete in-memory CSV source without attaching a
/// shell-owned capture runtime. Format Workers use this after their own Job
/// authority has bounded and revision-checked the source read.
pub fn inspect_csv_bytes(bytes: Vec<u8>, policy: &CsvOpenBudget) -> CommandResult<StagedCsvOpen> {
    let source_bytes = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    let (offset, bom) = csv_bom(bytes.get(..4).unwrap_or(&bytes))?;
    let offset = usize::try_from(offset).map_err(|_| "CSV BOM offset overflowed")?;
    inspect_csv_reader(
        std::io::Cursor::new(bytes).with_position(offset as u64),
        source_bytes,
        bom,
        policy,
    )
}

/// Validate and retain one already-positioned CSV reader. The caller owns the
/// source authority and may wrap the reader with cancellation or deadline
/// checks before handing it to this format-native scan.
pub fn inspect_csv_reader<R: Read>(
    reader: R,
    source_bytes: u64,
    bom: &'static str,
    policy: &CsvOpenBudget,
) -> CommandResult<StagedCsvOpen> {
    inspect_csv_reader_with(reader, source_bytes, bom, policy, CsvDialect::COMMA, |_| {
        Ok(())
    })
}

/// Validate one already-positioned reader with a detected dialect, handing
/// every validated data record to `visit` in source order. A visitor error
/// ends the scan with that error.
pub fn inspect_csv_reader_with<R: Read>(
    reader: R,
    source_bytes: u64,
    bom: &'static str,
    policy: &CsvOpenBudget,
    dialect: CsvDialect,
    visit: impl FnMut(&csv::StringRecord) -> CommandResult<()>,
) -> CommandResult<StagedCsvOpen> {
    if source_bytes > policy.source_bytes {
        return Err("CSV source exceeds csv-standard-v1 Open byte policy".to_owned());
    }
    scan_csv_reader(reader, source_bytes, bom, policy, dialect, visit)
}

trait CursorPosition: Sized {
    fn with_position(self, position: u64) -> Self;
}

impl<T> CursorPosition for std::io::Cursor<T> {
    fn with_position(mut self, position: u64) -> Self {
        self.set_position(position);
        self
    }
}

pub async fn stage_csv_reader<R>(
    reader: R,
    source_bytes: u64,
    bom: &'static str,
    policy: &CsvOpenBudget,
    runtime: &CaptureRuntime,
) -> CommandResult<StagedCsvOpen>
where
    R: Read + Send + 'static,
{
    stage_csv_reader_factory(source_bytes, policy, runtime, move || Ok((reader, bom))).await
}

async fn stage_csv_reader_factory<R, Factory>(
    source_bytes: u64,
    policy: &CsvOpenBudget,
    runtime: &CaptureRuntime,
    factory: Factory,
) -> CommandResult<StagedCsvOpen>
where
    R: Read + Send + 'static,
    Factory: FnOnce() -> CommandResult<(R, &'static str)> + Send + 'static,
{
    if source_bytes > policy.source_bytes {
        return Err("CSV source exceeds csv-standard-v1 Open byte policy".to_owned());
    }
    runtime
        .charge_metadata_source_read(source_bytes)
        .map_err(|error| error.to_string())?;
    let policy = policy.clone();
    runtime
        .run_blocking(move || {
            let (reader, bom) = factory()?;
            inspect_csv_reader(reader, source_bytes, bom, &policy)
        })
        .await
        .map_err(|error| error.to_string())
}

fn scan_csv_reader<R: Read>(
    reader: R,
    source_bytes: u64,
    bom: &'static str,
    policy: &CsvOpenBudget,
    dialect: CsvDialect,
    mut visit: impl FnMut(&csv::StringRecord) -> CommandResult<()>,
) -> CommandResult<StagedCsvOpen> {
    let validating = RecordEndingReader::new(reader);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(false)
        .delimiter(dialect.delimiter)
        .from_reader(validating);
    let headers = reader
        .headers()
        .map_err(|error| format!("CSV Header is malformed: {error}"))?
        .iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if headers.is_empty() || headers.iter().any(String::is_empty) {
        return Err("csv-standard-v1 requires a non-empty Header and names".to_owned());
    }
    if u64::try_from(headers.len()).unwrap_or(u64::MAX) > policy.header_fields {
        return Err("CSV Header field count exceeds Open policy".to_owned());
    }
    let unique = headers.iter().collect::<BTreeSet<_>>();
    if unique.len() != headers.len() {
        return Err("csv-standard-v1 requires unique Header names".to_owned());
    }
    let mut row_count = 0_u64;
    for record in reader.records() {
        let record = record.map_err(|error| format!("CSV record is malformed: {error}"))?;
        row_count = row_count.checked_add(1).ok_or("CSV row count overflow")?;
        if row_count > policy.records {
            return Err("CSV record count exceeds Open policy".to_owned());
        }
        if record
            .iter()
            .any(|field| u64::try_from(field.len()).unwrap_or(u64::MAX) > policy.field_bytes)
        {
            return Err("CSV field exceeds Open byte policy".to_owned());
        }
        visit(&record)?;
    }
    let record_ending = reader.into_inner().finish()?;
    let schema = Arc::new(Schema::new(
        headers
            .iter()
            .map(|name| Field::new(name, DataType::Utf8, false))
            .collect::<Vec<_>>(),
    ));
    let overview = CsvOverview {
        source_bytes,
        row_count,
        column_count: headers.len(),
        bom,
        record_ending,
        contract: CsvReadContract {
            contract_id: CSV_CONTRACT_ID,
            encoding: "UTF-8",
            delimiter: dialect.delimiter_text(),
            quote: "double quote",
            escape: "doubled quote",
            header: "required",
            comments: "none",
            empty_field: "empty string",
            schema: "all Utf8",
        },
        fields: headers,
    };
    let retained_bytes = u64::try_from(
        std::mem::size_of::<CsvSubject>()
            + overview.fields.capacity() * std::mem::size_of::<String>()
            + overview.fields.iter().map(String::capacity).sum::<usize>(),
    )
    .map_err(|_| "CSV retained accounting overflow".to_owned())?;
    if retained_bytes > policy.subject_retained_bytes {
        return Err("CSV subject retained bytes exceed Open policy".to_owned());
    }
    let subject = CsvSubject {
        overview,
        schema,
        retained_bytes,
    };
    Ok(StagedCsvOpen {
        retained_audit: RetainedAudit {
            retained_bytes,
            witnessed_subjects: 1,
            provider_paths: 0,
            opaque_handles: 0,
        },
        subject,
    })
}

pub fn csv_bom(prefix: &[u8]) -> CommandResult<(u64, &'static str)> {
    if prefix.starts_with(&[0xef, 0xbb, 0xbf]) {
        Ok((3, "present"))
    } else if prefix.starts_with(&[0xff, 0xfe])
        || prefix.starts_with(&[0xfe, 0xff])
        || prefix.starts_with(&[0, 0, 0xfe, 0xff])
        || prefix.starts_with(&[0xff, 0xfe, 0, 0])
    {
        Err("csv-standard-v1 accepts UTF-8 only".to_owned())
    } else {
        Ok((0, "absent"))
    }
}

struct RecordEndingReader<R> {
    inner: R,
    quoted: bool,
    pending_cr: bool,
    style: Option<&'static str>,
    failed: bool,
}

impl<R> RecordEndingReader<R> {
    fn new(inner: R) -> Self {
        Self {
            inner,
            quoted: false,
            pending_cr: false,
            style: None,
            failed: false,
        }
    }

    fn finish(self) -> CommandResult<&'static str> {
        if self.failed || self.pending_cr {
            return Err("csv-standard-v1 rejects bare CR record endings".to_owned());
        }
        if self.quoted {
            return Err("CSV source ends inside a quoted field".to_owned());
        }
        Ok(self.style.unwrap_or("none"))
    }

    fn classify(&mut self, byte: u8) -> io::Result<()> {
        if self.pending_cr {
            self.pending_cr = false;
            if byte != b'\n' {
                self.failed = true;
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "csv-standard-v1 rejects bare CR record endings",
                ));
            }
            return Ok(());
        }
        match byte {
            b'"' => self.quoted = !self.quoted,
            b'\r' if !self.quoted => {
                if self.style == Some("LF") {
                    self.failed = true;
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "csv-standard-v1 rejects mixed external record endings",
                    ));
                }
                self.style = Some("CRLF");
                self.pending_cr = true;
            }
            b'\n' if !self.quoted => {
                if self.style == Some("CRLF") {
                    self.failed = true;
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "csv-standard-v1 rejects mixed external record endings",
                    ));
                }
                self.style = Some("LF");
            }
            _ => {}
        }
        Ok(())
    }
}

impl<R: Read> Read for RecordEndingReader<R> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(output)?;
        for byte in &output[..read] {
            self.classify(*byte)?;
        }
        Ok(read)
    }
}

pub struct CsvBatchReader {
    reader: csv::Reader<Box<dyn Read + Send>>,
    schema: SchemaRef,
    batch_size: usize,
    finished: bool,
}

pub fn checked_arrow_reader(
    path: &Path,
    subject: &CsvSubject,
    batch_size: usize,
) -> CommandResult<CsvBatchReader> {
    let mut file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut bom = [0_u8; 3];
    let read = file.read(&mut bom).map_err(|error| error.to_string())?;
    if read < 3 || bom != [0xef, 0xbb, 0xbf] {
        file.seek(SeekFrom::Start(0))
            .map_err(|error| error.to_string())?;
    }
    checked_arrow_reader_from_read(Box::new(file) as Box<dyn Read + Send>, subject, batch_size)
}

pub fn checked_arrow_reader_from_read(
    reader: Box<dyn Read + Send>,
    subject: &CsvSubject,
    batch_size: usize,
) -> CommandResult<CsvBatchReader> {
    let reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(false)
        .from_reader(reader);
    Ok(CsvBatchReader {
        reader,
        schema: subject.schema(),
        batch_size: batch_size.max(1),
        finished: false,
    })
}

impl Iterator for CsvBatchReader {
    type Item = CommandResult<RecordBatch>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        let mut columns = vec![Vec::<String>::new(); self.schema.fields().len()];
        let mut record = csv::StringRecord::new();
        for _ in 0..self.batch_size {
            match self.reader.read_record(&mut record) {
                Ok(true) => {
                    if record.len() != columns.len() {
                        self.finished = true;
                        return Some(Err("CSV record width changed after Open".to_owned()));
                    }
                    for (column, value) in columns.iter_mut().zip(record.iter()) {
                        column.push(value.to_owned());
                    }
                }
                Ok(false) => {
                    self.finished = true;
                    break;
                }
                Err(error) => {
                    self.finished = true;
                    return Some(Err(format!("CSV read failed: {error}")));
                }
            }
        }
        if columns.first().is_none_or(Vec::is_empty) {
            return None;
        }
        let arrays = columns
            .into_iter()
            .map(|values| Arc::new(StringArray::from(values)) as ArrayRef)
            .collect();
        Some(
            RecordBatch::try_new(Arc::clone(&self.schema), arrays)
                .map_err(|error| error.to_string()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_capture::CaptureLimits;

    fn policy() -> CsvOpenBudget {
        CsvOpenBudget {
            subject_retained_bytes: 1024 * 1024,
            source_bytes: 1024 * 1024,
            header_fields: 100,
            records: 100,
            field_bytes: 1024,
        }
    }

    #[test]
    fn the_delimiter_is_detected_from_a_bounded_prefix() {
        let detect = |text: &str| detect_csv_dialect(text.as_bytes(), None).delimiter;
        assert_eq!(detect("id,name\n1,Ada\n"), b',');
        assert_eq!(detect("id\tname\n1\tAda\n"), b'\t');
        assert_eq!(detect("id;name;note\n1;Ada;x\n"), b';');
        assert_eq!(detect("id|name\n1|Ada\n"), b'|');
        // Commas inside quoted fields do not make a comma source wider.
        assert_eq!(detect("a\tb\n\"1,2\"\t3\n"), b'\t');
        // One column, or no consistent candidate, reads as comma.
        assert_eq!(detect("only\n1\n2\n"), b',');
        assert_eq!(detect("a,b\n1,2,3\n"), b',');
        // A tie between equally wide candidates goes to the preferred one.
        let tie = b"a\tb,c\n1\t2,3\n";
        assert_eq!(detect_csv_dialect(tie, None).delimiter, b',');
        assert_eq!(detect_csv_dialect(tie, Some(b'\t')).delimiter, b'\t');
        // Only the prefix is read; a record cut by the bound is not sampled.
        let mut long = String::from("x\ty\n");
        while long.len() <= DIALECT_SAMPLE_BYTES {
            long.push_str("1\t2\n");
        }
        long.push_str("3,4,5,6");
        assert_eq!(detect(&long), b'\t');
        assert_eq!(CsvDialect { delimiter: b'\t' }.delimiter_name(), "tab");
    }

    #[test]
    fn a_detected_dialect_validates_and_visits_every_record() {
        let bytes = b"id;name\n1;Ada\n2;\"semi;colon\"\n".to_vec();
        let dialect = detect_csv_dialect(&bytes, None);
        let mut seen = Vec::new();
        let staged = inspect_csv_reader_with(
            std::io::Cursor::new(bytes.clone()),
            bytes.len() as u64,
            "absent",
            &policy(),
            dialect,
            |record| {
                seen.push(record.get(1).unwrap_or_default().to_owned());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(staged.subject.overview().column_count, 2);
        assert_eq!(staged.subject.overview().contract.delimiter, ";");
        assert_eq!(seen, ["Ada", "semi;colon"]);
        assert_eq!(read_header(&bytes, dialect).unwrap(), ["id", "name"]);
        let refused = inspect_csv_reader_with(
            std::io::Cursor::new(bytes.clone()),
            bytes.len() as u64,
            "absent",
            &policy(),
            dialect,
            |_| Err("stop".to_owned()),
        );
        assert_eq!(refused.err().as_deref(), Some("stop"));
        // The comma entry point keeps the contract's historical default.
        let comma = inspect_csv_reader(
            std::io::Cursor::new(b"a,b\n1,2\n".to_vec()),
            8,
            "absent",
            &policy(),
        )
        .unwrap();
        assert_eq!(comma.subject.overview().contract.delimiter, ",");
    }

    #[tokio::test]
    async fn standard_v1_preserves_empty_strings_and_quoted_newlines() {
        let temp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(temp.path(), "id,name,note\r\n1,,\"two\r\nlines\"\r\n").unwrap();
        let runtime = CaptureRuntime::new(
            "csv-test",
            CaptureLimits {
                retained_bytes: 1024 * 1024,
                accounted_high_water_bytes: 2 * 1024 * 1024,
                metadata_source_read_bytes: 1024 * 1024,
                witnessed_subjects: 4,
                provider_paths: 4,
                opaque_handles: 4,
                deadline_millis: 10_000,
                max_blocking_tasks: 2,
                max_open_subjects: 2,
            },
        )
        .unwrap();
        let policy = CsvOpenBudget {
            subject_retained_bytes: 1024 * 1024,
            source_bytes: 1024 * 1024,
            header_fields: 100,
            records: 100,
            field_bytes: 1024,
        };
        let staged = stage_csv_open(temp.path(), &policy, &runtime)
            .await
            .unwrap();
        assert_eq!(staged.subject.overview().record_ending, "CRLF");
        assert_eq!(staged.subject.overview().row_count, 1);
        let batch = checked_arrow_reader(temp.path(), &staged.subject, 100)
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        let names = batch
            .column(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        assert_eq!(names.value(0), "");
    }
}
