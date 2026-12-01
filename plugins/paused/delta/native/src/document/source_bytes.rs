//! Exact retained source or decoded-string UTF-8 bytes; this module performs no I/O.
use super::*;
use prisena_model::document::{BYTE_WINDOW_BYTES, ByteView, byte_window_length, hex_of};
use prisena_plugin_sdk::document_support::encode_bytes_window;
use serde::{Deserialize, Serialize};

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "subject", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum BytesRequest {
    Checkpoint { member: u32 },
    Log { version: LogVersion },
    Schema {},
    Stats { file: u32 },
}
struct Subject<'a> {
    bytes: &'a [u8],
    file_offset: Option<u64>,
    label: &'static str,
    offset_label: &'static str,
    provenance: BlockProvenance,
}
fn subject<'a>(
    i: &'a DeltaInspection,
    request: &BytesRequest,
) -> Result<Subject<'a>, AdapterFailure> {
    let (bytes, source) = match request {
        BytesRequest::Checkpoint { member } => {
            (checkpoint::member(i, *member)?.bytes.as_ref(), true)
        }
        BytesRequest::Log { version } => (
            i.captured_logs
                .iter()
                .find(|log| log.version == version.get())
                .ok_or_else(|| failure("delta-bytes-log"))?
                .bytes
                .as_ref(),
            true,
        ),
        BytesRequest::Schema {} => (i.metadata.schema.raw.as_bytes(), false),
        BytesRequest::Stats { file } => (
            i.active_files
                .get(*file as usize)
                .and_then(|file| file.stats_raw.as_deref())
                .ok_or_else(|| failure("delta-bytes-stats"))?
                .as_bytes(),
            false,
        ),
    };
    Ok(Subject {
        bytes,
        file_offset: source.then_some(0),
        label: if source {
            "Captured source"
        } else {
            "Decoded string UTF-8"
        },
        offset_label: if source {
            "Member byte"
        } else {
            "Decoded UTF-8 byte"
        },
        provenance: if source {
            BlockProvenance::SourceArtifact
        } else {
            BlockProvenance::DecoderNative
        },
    })
}
pub(super) fn block(
    i: &DeltaInspection,
    request: &BytesRequest,
    title: &str,
) -> Result<Block, AdapterFailure> {
    let selected = subject(i, request)?;
    Ok(Block::Bytes {
        title: Some(title.into()),
        views: vec![ByteView {
            label: selected.label.into(),
            offset_label: selected.offset_label.into(),
            length: selected.bytes.len() as u64,
            file_offset: selected.file_offset,
            ranges: vec![],
            fields: vec![],
            first_window: Some(hex_of(
                &selected.bytes[..selected.bytes.len().min(BYTE_WINDOW_BYTES as usize)],
            )),
            read: Some(operation("bytes", json!(request))),
            unavailable: None,
        }],
        tool: None,
        icon: Some(FILE.into()),
        tone: None,
        provenance: Some(selected.provenance),
    })
}
pub(super) fn text_representable(text: &str) -> bool {
    text.chars()
        .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
}
pub(crate) fn bytes(
    i: &DeltaInspection,
    request: BytesRequest,
    window: u64,
) -> Result<Vec<u8>, AdapterFailure> {
    let selected = subject(i, &request)?;
    let length = selected.bytes.len() as u64;
    let count = byte_window_length(length, window).ok_or_else(|| failure("delta-bytes-window"))?;
    let start = window
        .checked_mul(BYTE_WINDOW_BYTES)
        .and_then(|offset| usize::try_from(offset).ok())
        .ok_or_else(|| failure("delta-bytes-window"))?;
    let end = start
        .checked_add(count as usize)
        .ok_or_else(|| failure("delta-bytes-window"))?;
    let bytes = selected
        .bytes
        .get(start..end)
        .ok_or_else(|| failure("delta-bytes-window"))?;
    encode_bytes_window(window, length, bytes)
}
