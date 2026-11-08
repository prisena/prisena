//! Source-borrowed encoded FetchResultRequest. No DTO/context/policy clone.
use super::WorkerConnectionError as E;
use prisena_format_plugin_contract::grpc_wire::{CallContext, ResultReference};
use prost::{Message, bytes::BufMut};
fn varint_len(mut v: u64) -> usize {
    let mut n = 1;
    while v >= 128 {
        v >>= 7;
        n += 1;
    }
    n
}
fn message_len<M: Message>(field: u32, value: &M) -> usize {
    let n = value.encoded_len();
    varint_len((u64::from(field) << 3) | 2) + varint_len(n as u64) + n
}
fn bytes_len(field: u32, value: &[u8]) -> usize {
    varint_len((u64::from(field) << 3) | 2) + varint_len(value.len() as u64) + value.len()
}
pub(super) fn encoded_len(
    context: &CallContext,
    result: &ResultReference,
    transfer: &str,
    evidence: Option<u32>,
) -> Result<usize, E> {
    message_len(1, context)
        .checked_add(message_len(2, result))
        .and_then(|n| n.checked_add(bytes_len(3, transfer.as_bytes())))
        .and_then(|n| n.checked_add(evidence.map_or(0, |v| 1 + varint_len(u64::from(v)))))
        .ok_or(E::CapacityExceeded)
}
pub(super) fn encode(
    context: &CallContext,
    result: &ResultReference,
    transfer: &str,
    evidence: Option<u32>,
    out: &mut Vec<u8>,
) {
    // These exact typed fields and numbers are the existing generated
    // FetchResultRequest; the immutable borrow was independently echo-bound.
    prost::encoding::message::encode(1, context, out);
    prost::encoding::message::encode(2, result, out);
    prost::encoding::encode_key(3, prost::encoding::WireType::LengthDelimited, out);
    prost::encoding::encode_varint(transfer.len() as u64, out);
    out.put_slice(transfer.as_bytes());
    if let Some(v) = evidence {
        prost::encoding::encode_key(4, prost::encoding::WireType::Varint, out);
        prost::encoding::encode_varint(u64::from(v), out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_format_plugin_contract::grpc_wire::{FetchResultRequest, JobReference};
    #[test]
    fn actualborrowed_result_encoder_matches_generated_request_without_context_or_policy_clones() {
        let context = CallContext {
            worker_epoch: Some("worker".into()),
            connection_epoch: 7,
        };
        let result = ResultReference {
            context: Some(context.clone()),
            job: Some(JobReference {
                job_id: Some("job".into()),
            }),
            result_id: Some("result".into()),
            object_sha256: vec![3; 32],
            ..Default::default()
        };
        for evidence in [None, Some(0), Some(12)] {
            let expected = FetchResultRequest {
                context: Some(context.clone()),
                result: Some(result.clone()),
                transfer_id: Some("transfer".into()),
                evidence_chunk: evidence,
            };
            let mut bytes =
                Vec::with_capacity(encoded_len(&context, &result, "transfer", evidence).unwrap());
            encode(&context, &result, "transfer", evidence, &mut bytes);
            assert_eq!(bytes, expected.encode_to_vec());
            assert_eq!(bytes.len(), bytes.capacity());
        }
    }
}
