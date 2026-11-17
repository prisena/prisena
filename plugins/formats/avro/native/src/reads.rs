//! Bounded live Preview and Block detail/byte reads over a Session descriptor.

use datafusion::arrow::datatypes::Schema;
use prisena_avro::AvroReadBudget;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext,
};
use prisena_model::document::{BYTE_WINDOW_BYTES, MAX_ROWS_COLUMNS, byte_window_length};
use prisena_plugin_sdk::document_support::{
    RowsWindow, bounded_utf8, decode_bytes_request, decode_rows_request, encode_bytes_window,
    encode_document_page, encode_rows_frame_from_iter,
};
use serde::Deserialize;
use std::sync::Arc;

use super::{AvroAdapter, AvroSession, document, format_failure, read_checkpoint, result};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EmptyRequest {}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BlockDetailRequest {
    block: u32,
    detail: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BytesRequest {
    block: u32,
    view: ByteView,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum ByteView {
    Stored,
    Decoded,
}

pub(super) struct BlockDetail {
    pub stored_first: Vec<u8>,
    pub decoded: Option<Result<DecodedFirst, String>>,
}
pub(super) struct DecodedFirst {
    pub length: u64,
    pub first: Vec<u8>,
}

fn decoded_payload(
    session: &AvroSession,
    ordinal: u32,
    context: &JobExecutionContext,
) -> Result<Vec<u8>, AdapterFailure> {
    let block = session.block(ordinal)?;
    context.authorize_read_attempt()?;
    let stored = session
        .source
        .read_range(block.payload_offset..block.sync_offset)?;
    let control = context.clone();
    let payload = prisena_avro::decode_block_payload(
        &session.inspection,
        &stored,
        &AvroReadBudget::default(),
        move || read_checkpoint(&control),
    );
    // A changed/revoked/canceled source explains a decoder failure and is never
    // restated as a valid-but-unavailable derived view.
    context.authorize_read_attempt()?;
    session.source.ensure_unchanged()?;
    payload.map_err(|message| format_failure(&message, "block-payload"))
}

pub(super) fn stored_window(
    session: &AvroSession,
    ordinal: u32,
    window: u64,
) -> Result<Vec<u8>, AdapterFailure> {
    let block = session.block(ordinal)?;
    let total = block.sync_offset + 16 - block.offset;
    let length = byte_window_length(total, window)
        .ok_or_else(|| AdapterFailure::new("invalidByteWindow", "avro-block"))?;
    let start = window
        .checked_mul(BYTE_WINDOW_BYTES)
        .and_then(|n| block.offset.checked_add(n))
        .ok_or_else(|| AdapterFailure::new("invalidByteWindow", "avro-block"))?;
    let bytes = session.source.read_range(start..start + length)?;
    encode_bytes_window(window, total, &bytes)
}

pub(super) fn block_bytes(
    adapter: &AvroAdapter,
    job: AdapterJob,
    context: JobExecutionContext,
) -> Result<AdapterResult, AdapterFailure> {
    let marker: serde_json::Value = super::decode(&job.private_request, "avro-block-bytes")?;
    let session = adapter.session_for_job(&job)?;
    context.authorize_read_attempt()?;
    let private_result = if marker.get("detail").is_some() {
        let request: BlockDetailRequest = super::decode(&job.private_request, "avro-block-detail")?;
        if !request.detail {
            return Err(AdapterFailure::new("invalidRequest", "avro-block-detail"));
        }
        let block = session.block(request.block)?;
        let length = block.sync_offset + 16 - block.offset;
        let end = block.offset + length.min(BYTE_WINDOW_BYTES);
        let stored_first = session.source.read_range(block.offset..end)?.to_vec();
        let decoded = if session.inspection.compression == "null" {
            None
        } else {
            Some(match decoded_payload(&session, request.block, &context) {
                Ok(bytes) => Ok(DecodedFirst {
                    length: bytes.len() as u64,
                    first: bytes[..bytes.len().min(BYTE_WINDOW_BYTES as usize)].to_vec(),
                }),
                Err(failure) if failure.code == "avroReadFailed" => Err(failure
                    .diagnostic()
                    .as_ref()
                    .map(|d| bounded_utf8(d.message, 4096))
                    .unwrap_or_else(|| {
                        "The payload is invalid or exceeds its decoded/workspace byte budget."
                            .into()
                    })),
                Err(failure) => return Err(failure),
            })
        };
        encode_document_page(document::block(
            &session,
            request.block,
            Some(BlockDetail {
                stored_first,
                decoded,
            }),
        )?)?
    } else {
        let (request, window) =
            decode_bytes_request::<BytesRequest>(&job.private_request, "avro-block-bytes")?;
        match request.view {
            ByteView::Stored => stored_window(&session, request.block, window)?,
            ByteView::Decoded => {
                if window
                    >= (AvroReadBudget::default().max_decoded_block_bytes as u64)
                        .div_ceil(BYTE_WINDOW_BYTES)
                {
                    return Err(AdapterFailure::new(
                        "invalidByteWindow",
                        "avro-block-decoded",
                    ));
                }
                let bytes = decoded_payload(&session, request.block, &context)?;
                let total = bytes.len() as u64;
                let length = byte_window_length(total, window).ok_or_else(|| {
                    AdapterFailure::new("invalidByteWindow", "avro-block-decoded")
                })?;
                let start = window
                    .checked_mul(BYTE_WINDOW_BYTES)
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or_else(|| {
                        AdapterFailure::new("invalidByteWindow", "avro-block-decoded")
                    })?;
                encode_bytes_window(window, total, &bytes[start..start + length as usize])?
            }
        }
    };
    context.admit_read_completion()?;
    session.source.ensure_unchanged()?;
    context.check_cancelled()?;
    Ok(result(private_result))
}

pub(super) fn preview(
    adapter: &AvroAdapter,
    job: AdapterJob,
    context: JobExecutionContext,
) -> Result<AdapterResult, AdapterFailure> {
    let (_, window) = decode_rows_request::<EmptyRequest>(&job.private_request, "avro-preview")?;
    let session = adapter.session_for_job(&job)?;
    let source_schema = session.schema()?;
    context.authorize_read_attempt()?;
    let indices = (0..source_schema.fields().len().min(MAX_ROWS_COLUMNS)).collect::<Vec<_>>();
    let schema = Arc::new(Schema::new(
        indices
            .iter()
            .map(|&i| source_schema.field(i).clone())
            .collect::<Vec<_>>(),
    ));
    let offset = window.offset.min(session.inspection.total_rows);
    let keep = window
        .limit
        .min(job.result_policy.rows)
        .min(session.inspection.total_rows - offset);
    let end = offset
        .checked_add(keep)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| AdapterFailure::new("previewRecordLimit", "avro"))?;
    let budget = AvroReadBudget::default();
    if end > budget.max_rows {
        return Err(AdapterFailure::new(
            "previewRecordLimit",
            "avro-prefix-scan",
        ));
    }
    let control = context.clone();
    let reader = prisena_avro::read_batches(
        session.source.reader(),
        &session.inspection,
        budget,
        Some(end),
        move || read_checkpoint(&control),
    )
    .map_err(|message| {
        session
            .source
            .ensure_unchanged()
            .err()
            .or_else(|| context.authorize_read_attempt().err())
            .unwrap_or_else(|| format_failure(&message, "preview"))
    })?;
    let mut reader = reader;
    let mut skip = offset;
    let mut remaining = keep;
    let read_context = context.clone();
    let read_source = session.source.clone();
    let batches = std::iter::from_fn(move || {
        if remaining == 0 {
            return None;
        }
        loop {
            if let Err(failure) = read_context.authorize_read_attempt() {
                remaining = 0;
                return Some(Err(failure));
            }
            let batch = match reader.next()? {
                Ok(batch) => batch,
                Err(error) => {
                    remaining = 0;
                    return Some(Err(read_source
                        .ensure_unchanged()
                        .err()
                        .or_else(|| read_context.authorize_read_attempt().err())
                        .unwrap_or_else(|| format_failure(&error.to_string(), "preview"))));
                }
            };
            let rows = batch.num_rows() as u64;
            if skip >= rows {
                skip -= rows;
                continue;
            }
            let take = (rows - skip).min(remaining);
            let output = batch
                .slice(skip as usize, take as usize)
                .project(&indices)
                .map_err(|_| AdapterFailure::new("previewFailed", "avro-projection"));
            remaining -= take;
            skip = 0;
            return Some(output);
        }
    });
    let mut warnings = vec!["Record totals are declared by captured Block framing. A Preview validates only the decoded prefix needed for this window.".into()];
    if source_schema.fields().len() > MAX_ROWS_COLUMNS {
        warnings.push(format!(
            "This window carries the first {MAX_ROWS_COLUMNS} of {} columns.",
            source_schema.fields().len()
        ));
    }
    if keep < window.limit.min(session.inspection.total_rows - offset) {
        warnings.push("The frozen Job row ceiling limits this window.".into());
    }
    let private_result = encode_rows_frame_from_iter(
        schema,
        batches,
        RowsWindow {
            offset,
            limit: window.limit,
            total: Some(session.inspection.total_rows),
            scope: &[],
            unavailable: None,
            total_columns: source_schema.fields().len() as u64,
            annotations: &[],
            notes: &[],
            warnings: &warnings,
        },
        job.result_policy.payload_bytes,
    )?;
    context.admit_read_completion()?;
    session.source.ensure_unchanged()?;
    context.check_cancelled()?;
    Ok(result(private_result))
}
