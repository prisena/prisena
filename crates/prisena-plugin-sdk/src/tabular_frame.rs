//! The one binary private result for tabular data (ADR-0155, P4).
//!
//! ```text
//! [u32 big-endian header length H][H bytes of UTF-8 JSON header][Arrow IPC stream]
//! ```
//!
//! The header is a closed JSON object whose `schemaVersion` names its shape
//! (`prisena-query-run-result-v3` for a Query Run's Results, which describe
//! the rows alone, or `prisena-document-rows-v1` for an Inspection Document
//! `rows` window). A Query Run's plan phases and metrics travel in its Run
//! Evidence segment, never in this frame. The body is one Arrow IPC *stream* (schema,
//! record batches, end-of-stream marker); a payload with nothing to describe
//! carries a stream of an empty schema. The header is bounded by
//! [`MAX_FRAME_HEADER_BYTES`] and the whole frame by the Job's result
//! allowance; a frame that cannot fit is `resultTooLarge`.

use prisena_format_worker_runtime::AdapterFailure;
use serde::Serialize;

use crate::plugin_support::serialization_failure;

#[cfg(any(test, feature = "test-support"))]
pub const QUERY_RUN_RESULT_SCHEMA: &str = prisena_model::query_result::QUERY_RUN_RESULT_SCHEMA_V3;

/// Fixed ceiling of one frame header, independent of the Job allowance.
pub const MAX_FRAME_HEADER_BYTES: usize = 16 * 1024 * 1024;
const LENGTH_PREFIX_BYTES: u64 = 4;

/// Serialize one frame header, refusing one over the fixed ceiling.
pub fn encode_header(header: &impl Serialize) -> Result<Vec<u8>, AdapterFailure> {
    let bytes = serde_json::to_vec(header).map_err(|error| serialization_failure(&error))?;
    if bytes.len() > MAX_FRAME_HEADER_BYTES {
        return Err(AdapterFailure::new("resultTooLarge", "result-header"));
    }
    Ok(bytes)
}

/// The body bytes a frame with this header may still carry under `maximum`.
pub fn body_allowance(header: &[u8], maximum: u64) -> Option<u64> {
    maximum.checked_sub(LENGTH_PREFIX_BYTES.saturating_add(header.len() as u64))
}

/// Assemble one frame. Exceeding `maximum` is the Job's `resultTooLarge`.
pub fn encode_frame(
    header: &[u8],
    ipc_stream: &[u8],
    maximum: u64,
) -> Result<Vec<u8>, AdapterFailure> {
    let length = u32::try_from(header.len())
        .ok()
        .filter(|length| *length as usize <= MAX_FRAME_HEADER_BYTES)
        .ok_or_else(|| AdapterFailure::new("resultTooLarge", "result-header"))?;
    let total = LENGTH_PREFIX_BYTES
        .saturating_add(header.len() as u64)
        .saturating_add(ipc_stream.len() as u64);
    if total > maximum {
        return Err(AdapterFailure::new("resultTooLarge", "result"));
    }
    let mut frame = Vec::with_capacity(total as usize);
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(header);
    frame.extend_from_slice(ipc_stream);
    Ok(frame)
}

/// Split one frame into its JSON header and decoded Arrow batches; a test
/// helper that panics on a malformed frame.
#[cfg(any(test, feature = "test-support"))]
pub fn decode_frame(
    frame: &[u8],
) -> (
    serde_json::Value,
    datafusion::arrow::datatypes::SchemaRef,
    Vec<datafusion::arrow::record_batch::RecordBatch>,
) {
    let length = u32::from_be_bytes(frame[..4].try_into().unwrap()) as usize;
    let header = serde_json::from_slice(&frame[4..4 + length]).unwrap();
    let reader = datafusion::arrow::ipc::reader::StreamReader::try_new(
        std::io::Cursor::new(&frame[4 + length..]),
        None,
    )
    .unwrap();
    let schema = reader.schema();
    let batches = reader.collect::<Result<Vec<_>, _>>().unwrap();
    (header, schema, batches)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use datafusion::arrow::array::Int32Array;
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    use datafusion::arrow::record_batch::RecordBatch;
    use prisena_query::encode_ipc_stream;

    use super::*;

    #[test]
    fn a_frame_round_trips_its_header_and_arrow_rows() {
        let schema = Arc::new(Schema::new(vec![Field::new("n", DataType::Int32, false)]));
        let batch = RecordBatch::try_new(
            Arc::clone(&schema),
            vec![Arc::new(Int32Array::from(vec![1, 2, 3]))],
        )
        .unwrap();
        let ipc = encode_ipc_stream(&schema, &[batch]).unwrap();
        let header = encode_header(&serde_json::json!({
            "schemaVersion": QUERY_RUN_RESULT_SCHEMA,
            "rows": 3,
        }))
        .unwrap();
        let frame = encode_frame(&header, &ipc, u64::MAX).unwrap();
        assert_eq!(
            u32::from_be_bytes(frame[..4].try_into().unwrap()) as usize,
            header.len()
        );
        let (decoded, decoded_schema, batches) = decode_frame(&frame);
        assert_eq!(decoded["schemaVersion"], QUERY_RUN_RESULT_SCHEMA);
        assert_eq!(decoded_schema, schema);
        assert_eq!(batches[0].num_rows(), 3);

        assert_eq!(
            encode_frame(&header, &ipc, frame.len() as u64 - 1).unwrap_err(),
            AdapterFailure::new("resultTooLarge", "result")
        );
        assert_eq!(
            body_allowance(&header, frame.len() as u64),
            Some(ipc.len() as u64)
        );
        assert_eq!(body_allowance(&header, 3), None);
    }

    #[test]
    fn an_oversized_header_is_refused_before_a_frame_exists() {
        let oversized = "x".repeat(MAX_FRAME_HEADER_BYTES);
        assert_eq!(
            encode_header(&serde_json::json!({ "text": oversized })).unwrap_err(),
            AdapterFailure::new("resultTooLarge", "result-header")
        );
    }

    #[test]
    fn serialization_failures_classify_the_value_without_keeping_its_text() {
        struct Unserializable;

        impl Serialize for Unserializable {
            fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
                Err(serde::ser::Error::custom(
                    "private value from the serializer",
                ))
            }
        }

        let expected = AdapterFailure::new("privateResult", "serialization")
            .with_static_developer_detail("A private result value could not be serialized");
        for failure in [
            encode_header(&Unserializable).unwrap_err(),
            crate::plugin_support::encode(&Unserializable).unwrap_err(),
        ] {
            assert_eq!(failure, expected);
            assert_eq!(
                failure.developer_detail().map(|detail| detail.message()),
                expected.developer_detail().map(|detail| detail.message()),
            );
            assert!(!failure.owns_developer_detail());
        }
    }
}
