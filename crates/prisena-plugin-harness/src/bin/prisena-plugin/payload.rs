use std::fmt::{self, Write};

use arrow_cast::display::{ArrayFormatter, FormatOptions};
use arrow_ipc::reader::StreamReader;
use prisena_format_plugin_host::HostJobResult;
use prisena_model::document::{
    DOCUMENT_BYTES_SCHEMA_V1, DOCUMENT_OUTLINE_SCHEMA_V1, DOCUMENT_PAGE_SCHEMA_V1,
    DocumentBytesWindowV1, DocumentOutlineResultV1, DocumentPageResultV1, DocumentRowsHeaderV1,
    DocumentRowsRequestV1, OpenDocumentResultV1,
};
use prisena_model::query_result::{
    MAX_IDENTITY_CHARS, MAX_RESULT_PAYLOAD_BYTES, QUERY_RUN_RESULT_SCHEMA_V3, ResultColumn,
};
use prisena_plugin_harness::HarnessError;
use prisena_plugin_sdk::tabular_frame::MAX_FRAME_HEADER_BYTES;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const DOCUMENT_BYTES: usize = 16 * 1024;
const SAMPLE_ROWS: usize = 8;
const SAMPLE_COLUMNS: usize = 8;
const CELL_BYTES: usize = 96;
pub const OUTPUT_BYTES: usize = 1024 * 1024;

pub struct Opened {
    pub source_revision: String,
    pub summary: Value,
}

pub fn open(result: &HostJobResult) -> Result<Opened, HarnessError> {
    let document: OpenDocumentResultV1 = serde_json::from_slice(&result.private_result)?;
    document
        .validate()
        .map_err(|_| HarnessError::InvalidReply("Inspection Document"))?;
    let worker_session = result
        .reference
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.as_deref());
    if worker_session != Some(document.overview.session_id.as_str()) {
        return Err(HarnessError::InvalidReply("Open Session identity"));
    }
    let pages = document.document.pages.iter().take(12).map(|page| {
        json!({"id": text_prefix(&page.id, 128), "title": text_prefix(&page.title, 128)})
    }).collect::<Vec<_>>();
    let bytes = result.private_result.len();
    let summary = json!({
        "sourceName": text_prefix(&document.overview.source_name, 256),
        "sourceRevision": document.overview.source_revision,
        "fileSize": document.overview.file_size,
        "pageCount": document.document.pages.len(),
        "pages": pages,
        "document": bounded(&document, bytes)?,
        "contentTruncated": bytes > DOCUMENT_BYTES,
        "encodedBytes": bytes,
    });
    Ok(Opened {
        source_revision: document.overview.source_revision,
        summary,
    })
}

pub fn document(bytes: Vec<u8>) -> Result<Value, HarnessError> {
    let value: Value = serde_json::from_slice(&bytes)?;
    let length = bytes.len();
    let invalid = |_| HarnessError::InvalidReply("Document bounds");
    let (schema, content, summary) = match value["schemaVersion"].as_str() {
        Some(DOCUMENT_PAGE_SCHEMA_V1) => {
            let page: DocumentPageResultV1 = serde_json::from_value(value)?;
            page.validate().map_err(invalid)?;
            let summary = json!({"id": page.page.id, "title": text_prefix(&page.page.title, 128), "blocks": page.page.blocks.len()});
            (DOCUMENT_PAGE_SCHEMA_V1, bounded(&page, length)?, summary)
        }
        Some(DOCUMENT_OUTLINE_SCHEMA_V1) => {
            let outline: DocumentOutlineResultV1 = serde_json::from_value(value)?;
            outline.validate().map_err(invalid)?;
            (
                DOCUMENT_OUTLINE_SCHEMA_V1,
                bounded(&outline, length)?,
                json!({"nodes": outline.nodes.len()}),
            )
        }
        Some(DOCUMENT_BYTES_SCHEMA_V1) => {
            let window: DocumentBytesWindowV1 = serde_json::from_value(value)?;
            window.validate().map_err(invalid)?;
            (
                DOCUMENT_BYTES_SCHEMA_V1,
                bounded(&window, length)?,
                json!({"window": window.window, "length": window.length}),
            )
        }
        _ => return Err(HarnessError::InvalidReply("Document payload schema")),
    };
    Ok(json!({
        "schemaVersion": schema,
        "summary": summary,
        "content": content,
        "contentTruncated": length > DOCUMENT_BYTES,
        "encodedBytes": length,
    }))
}

fn bounded(value: &impl Serialize, bytes: usize) -> Result<Option<Value>, HarnessError> {
    (bytes <= DOCUMENT_BYTES)
        .then(|| serde_json::to_value(value))
        .transpose()
        .map_err(Into::into)
}

pub fn rows(bytes: Vec<u8>, request: &DocumentRowsRequestV1) -> Result<Value, HarnessError> {
    let (header, ipc) = split_frame(&bytes)?;
    let header: DocumentRowsHeaderV1 = serde_json::from_slice(header)?;
    header
        .validate()
        .map_err(|_| HarnessError::InvalidReply("Rows header"))?;
    let expected_offset = header
        .total
        .map_or(request.offset, |total| request.offset.min(total));
    if header.offset != expected_offset || header.limit != request.limit {
        return Err(HarnessError::InvalidReply("Rows window echo"));
    }
    let sample = sample(ipc, &header.columns, header.retained_rows)?;
    Ok(json!({
        "schemaVersion": header.schema_version,
        "offset": header.offset,
        "limit": header.limit,
        "totalRows": header.total,
        "retainedRows": header.retained_rows,
        "byteLimited": header.byte_limited,
        "unavailable": header.unavailable,
        "sample": sample,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueryHeader {
    schema_version: String,
    run_id: String,
    sql: String,
    target_revision: String,
    columns: Vec<ResultColumn>,
    coverage: Coverage,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Coverage {
    total_rows: u64,
    retained_rows: u64,
}

pub fn query(
    result: &HostJobResult,
    sql: &str,
    source_revision: &str,
) -> Result<Value, HarnessError> {
    let (header, ipc) = split_frame(&result.private_result)?;
    let header: QueryHeader = serde_json::from_slice(header)?;
    let envelope = result
        .query_run
        .as_ref()
        .ok_or(HarnessError::InvalidReply("Run envelope"))?;
    let coverage = envelope
        .result_coverage
        .as_ref()
        .ok_or(HarnessError::InvalidReply("Run coverage"))?;
    let worker_job = result
        .reference
        .job
        .as_ref()
        .and_then(|job| job.job_id.as_deref());
    if header.schema_version != QUERY_RUN_RESULT_SCHEMA_V3
        || Some(header.run_id.as_str()) != worker_job
        || header.sql != sql
        || header.target_revision != source_revision
        || header.target_revision.chars().count() > MAX_IDENTITY_CHARS
        || header.coverage.total_rows != coverage.total_rows
        || header.coverage.retained_rows != coverage.retained_rows
        || coverage.result_payload_bytes != result.private_result.len() as u64
    {
        return Err(HarnessError::InvalidReply("Query frame binding"));
    }
    let sample = sample(ipc, &header.columns, header.coverage.retained_rows)?;
    Ok(json!({
        "schemaVersion": header.schema_version,
        "runId": envelope.run_id,
        "targetRevision": header.target_revision,
        "engine": envelope.engine,
        "totalRows": coverage.total_rows,
        "retainedRows": coverage.retained_rows,
        "evidenceBytes": envelope.evidence_segment.bytes,
        "sample": sample,
    }))
}

fn split_frame(bytes: &[u8]) -> Result<(&[u8], &[u8]), HarnessError> {
    let invalid = HarnessError::InvalidReply("tabular frame");
    let prefix: [u8; 4] = bytes
        .get(..4)
        .and_then(|slice| slice.try_into().ok())
        .ok_or(invalid)?;
    let length = u32::from_be_bytes(prefix) as usize;
    if length == 0
        || length > MAX_FRAME_HEADER_BYTES
        || bytes.len() as u64 > MAX_RESULT_PAYLOAD_BYTES
    {
        return Err(HarnessError::InvalidReply("tabular frame bound"));
    }
    let (header, body) = bytes[4..]
        .split_at_checked(length)
        .ok_or(HarnessError::InvalidReply("tabular header extent"))?;
    if body.is_empty() {
        return Err(HarnessError::InvalidReply("Arrow stream"));
    }
    Ok((header, body))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Sample {
    column_count: usize,
    columns: Vec<Column>,
    rows: Vec<Vec<Option<String>>>,
    truncated: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Column {
    name: String,
    data_type: String,
}

fn sample(ipc: &[u8], columns: &[ResultColumn], retained: u64) -> Result<Sample, HarnessError> {
    let mut reader =
        StreamReader::try_new(ipc, None).map_err(|_| HarnessError::InvalidReply("Arrow schema"))?;
    let schema = reader.schema();
    if schema.fields.len() != columns.len()
        || !schema
            .fields
            .iter()
            .zip(columns)
            .all(|(field, column)| field.name() == &column.name)
    {
        return Err(HarnessError::InvalidReply(
            "Arrow schema and header columns",
        ));
    }
    let mut sample = Sample {
        column_count: columns.len(),
        columns: columns
            .iter()
            .take(SAMPLE_COLUMNS)
            .map(|column| Column {
                name: text_prefix(&column.name, 128).to_owned(),
                data_type: text_prefix(&column.data_type, 128).to_owned(),
            })
            .collect(),
        rows: Vec::new(),
        truncated: retained > SAMPLE_ROWS as u64
            || columns.len() > SAMPLE_COLUMNS
            || columns
                .iter()
                .take(SAMPLE_COLUMNS)
                .any(|column| column.name.len() > 128 || column.data_type.len() > 128),
    };
    let options = FormatOptions::default();
    let mut rows = 0_u64;
    for batch in &mut reader {
        let batch = batch.map_err(|_| HarnessError::InvalidReply("Arrow record batch"))?;
        rows = rows
            .checked_add(batch.num_rows() as u64)
            .filter(|rows| *rows <= retained)
            .ok_or(HarnessError::InvalidReply("Arrow row count"))?;
        if sample.rows.len() == SAMPLE_ROWS {
            continue;
        }
        let formatters = batch
            .columns()
            .iter()
            .take(SAMPLE_COLUMNS)
            .map(|column| ArrayFormatter::try_new(column.as_ref(), &options).ok())
            .collect::<Vec<_>>();
        let count = batch.num_rows().min(SAMPLE_ROWS - sample.rows.len());
        for index in 0..count {
            let mut row = Vec::with_capacity(formatters.len());
            for (column, formatter) in batch.columns().iter().zip(&formatters) {
                if column.is_null(index) {
                    row.push(None);
                    continue;
                }
                let mut cell = Cell::default();
                let printed = formatter
                    .as_ref()
                    .is_some_and(|value| value.value(index).write(&mut cell).is_ok());
                if printed || cell.truncated {
                    sample.truncated |= cell.truncated;
                    row.push(Some(cell.text));
                } else {
                    sample.truncated = true;
                    row.push(Some("[display unavailable]".into()));
                }
            }
            sample.rows.push(row);
        }
    }
    if rows != retained {
        return Err(HarnessError::InvalidReply("Arrow row count"));
    }
    Ok(sample)
}

#[derive(Default)]
struct Cell {
    text: String,
    truncated: bool,
}

impl Write for Cell {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        let prefix = text_prefix(value, CELL_BYTES - self.text.len());
        self.text.push_str(prefix);
        if prefix.len() < value.len() {
            self.truncated = true;
            return Err(fmt::Error);
        }
        Ok(())
    }
}

pub fn text_prefix(value: &str, bound: usize) -> &str {
    &value[..value.floor_char_boundary(bound.min(value.len()))]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_truncated_frames_before_reading_arrow() {
        for frame in [
            b"\0".as_slice(),
            b"\0\0\0\0xx",
            b"\0\0\0\x04{}",
            b"\0\0\0\x02{}",
        ] {
            assert!(split_frame(frame).is_err());
        }
    }

    #[test]
    fn cell_budget_counts_utf8_and_leaves_no_partial_character() {
        let mut cell = Cell::default();
        cell.write_str(&"x".repeat(CELL_BYTES - 1)).unwrap();
        assert!(cell.write_str("表more").is_err());
        assert_eq!(cell.text.len(), CELL_BYTES - 1);
        assert!(cell.truncated);
    }
}
