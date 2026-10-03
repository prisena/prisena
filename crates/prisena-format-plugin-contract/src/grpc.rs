//! Generated gRPC interface and fixed transport bounds for the private
//! host/Format Worker connection.

use prost::Message;
use sha2::{Digest, Sha256};

pub const CONTROL_ENCODED_MESSAGE_BYTES: usize = 64 * 1024;
pub const BULK_ENCODED_MESSAGE_BYTES: usize = 256 * 1024;
pub const BULK_CHUNK_ENVELOPE_BYTES: usize = 1024;
pub const BULK_CHUNK_PAYLOAD_BYTES: usize = BULK_ENCODED_MESSAGE_BYTES - BULK_CHUNK_ENVELOPE_BYTES;
pub const CONTROL_CONCURRENT_STREAMS: u32 = 16;
pub const BULK_CONCURRENT_STREAMS: u32 = 8;
pub const HTTP2_FLOW_CONTROL_WINDOW_BYTES: u32 = 64 * 1024;
pub const HANDSHAKE_TIMEOUT_MILLIS: u64 = 5_000;
pub const AGGREGATE_CONTROL_BUFFER_BYTES: usize = 1024 * 1024;
pub const AGGREGATE_BULK_BUFFER_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_TRANSFER_OBJECT_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_TRANSFER_CHUNKS: u32 = 4_096;
/// The descriptor lane carries what the gRPC lanes cannot: one `AF_UNIX`
/// datagram per open descriptor, its only bytes the ticket that names it and
/// its only right the descriptor (`SCM_RIGHTS`). A grant names its ticket
/// (ADR-0165).
pub const DESCRIPTOR_TICKET_BYTES: usize = 32;
/// Delivered descriptors a Worker holds before a Job claims them; past this
/// it closes the oldest.
pub const MAX_PENDING_DESCRIPTORS: usize = 64;

/// A descriptor ticket: 32 lowercase hexadecimal digits.
pub fn valid_descriptor_ticket(value: &str) -> bool {
    value.len() == DESCRIPTOR_TICKET_BYTES
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The longest sandbox extension token an output grant carries (ADR-0167).
pub const MAX_SANDBOX_EXTENSION_BYTES: usize = 2_048;

/// A sandbox extension token as the Host issued it: printable ASCII with no
/// space, within [`MAX_SANDBOX_EXTENSION_BYTES`]. Its content is opaque.
pub fn valid_sandbox_extension(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_SANDBOX_EXTENSION_BYTES
        && value.bytes().all(|byte| byte.is_ascii_graphic())
}

pub fn valid_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub fn valid_wire_id(value: &str, maximum: usize) -> bool {
    !value.is_empty()
        && value.len() <= maximum
        && value.as_bytes()[0].is_ascii_lowercase()
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'_' | b'-')
        })
        && !value.contains("..")
}

pub mod wire {
    tonic::include_proto!("prisena.format_worker.v2");
}

pub const FILE_DESCRIPTOR_SET: &[u8] =
    tonic::include_file_descriptor_set!("prisena_format_worker_descriptor");

pub fn submission_envelope_sha256(request: &wire::SubmitJobRequest) -> Vec<u8> {
    let mut canonical = request.clone();
    canonical.context = None;
    if let Some(submission) = canonical.submission.as_mut() {
        submission.envelope_sha256.clear();
    }
    Sha256::digest(canonical.encode_to_vec()).to_vec()
}

pub fn in_memory_job_policy_schema_sha256() -> String {
    crate::worker_job_policy_schema_sha256_v1().0
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransferValidationError {
    ContextMismatch,
    BoundsExceeded,
    Malformed,
    DigestMismatch,
    Incomplete,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedTransfer {
    pub transfer_id: String,
    pub encoded_bytes: u64,
    pub object_sha256: Vec<u8>,
    pub chunks: u32,
}

pub struct TransferValidator {
    transfer_id: Option<String>,
    expected_ordinal: u32,
    received: u64,
    declared_total: Option<u64>,
    object_sha256: Option<Vec<u8>>,
    digest: Sha256,
    completed: Option<ValidatedTransfer>,
}

impl Default for TransferValidator {
    fn default() -> Self {
        Self {
            transfer_id: None,
            expected_ordinal: 0,
            received: 0,
            declared_total: None,
            object_sha256: None,
            digest: Sha256::new(),
            completed: None,
        }
    }
}

impl TransferValidator {
    pub fn observe(
        &mut self,
        chunk: &wire::TransferChunk,
        expected_context: &wire::CallContext,
    ) -> Result<(), TransferValidationError> {
        if self.completed.is_some()
            || chunk.context.as_ref() != Some(expected_context)
            || chunk.ordinal != self.expected_ordinal
        {
            return Err(if chunk.context.as_ref() != Some(expected_context) {
                TransferValidationError::ContextMismatch
            } else {
                TransferValidationError::Malformed
            });
        }
        if chunk.payload.len() > BULK_CHUNK_PAYLOAD_BYTES
            || self.expected_ordinal >= MAX_TRANSFER_CHUNKS
            || chunk.encoded_total > MAX_TRANSFER_OBJECT_BYTES
        {
            return Err(TransferValidationError::BoundsExceeded);
        }
        if chunk.payload.is_empty() && !chunk.final_chunk {
            return Err(TransferValidationError::Malformed);
        }
        let transfer_id = chunk
            .transfer_id
            .as_deref()
            .filter(|value| valid_wire_id(value, 96))
            .ok_or(TransferValidationError::Malformed)?;
        if self
            .transfer_id
            .as_deref()
            .is_some_and(|current| current != transfer_id)
            || self
                .declared_total
                .is_some_and(|total| total != chunk.encoded_total)
            || chunk.object_sha256.len() != 32
            || self
                .object_sha256
                .as_ref()
                .is_some_and(|digest| digest != &chunk.object_sha256)
            || chunk.offset != self.received
        {
            return Err(TransferValidationError::Malformed);
        }
        let received = self
            .received
            .checked_add(chunk.payload.len() as u64)
            .ok_or(TransferValidationError::BoundsExceeded)?;
        if received > chunk.encoded_total || chunk.final_chunk != (received == chunk.encoded_total)
        {
            return Err(TransferValidationError::Malformed);
        }

        self.transfer_id = Some(transfer_id.to_owned());
        self.declared_total = Some(chunk.encoded_total);
        self.object_sha256 = Some(chunk.object_sha256.clone());
        self.digest.update(&chunk.payload);
        self.received = received;
        self.expected_ordinal += 1;
        if chunk.final_chunk {
            let observed_sha256 = self.digest.clone().finalize().to_vec();
            if observed_sha256 != chunk.object_sha256 {
                return Err(TransferValidationError::DigestMismatch);
            }
            self.completed = Some(ValidatedTransfer {
                transfer_id: transfer_id.to_owned(),
                encoded_bytes: received,
                object_sha256: observed_sha256,
                chunks: self.expected_ordinal,
            });
        }
        Ok(())
    }

    pub fn finish(self) -> Result<ValidatedTransfer, TransferValidationError> {
        self.completed.ok_or(TransferValidationError::Incomplete)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> wire::CallContext {
        wire::CallContext {
            worker_epoch: Some("worker-epoch".into()),
            connection_epoch: 1,
        }
    }

    fn chunk(ordinal: u32, total: u64, digest: &[u8], final_chunk: bool) -> wire::TransferChunk {
        wire::TransferChunk {
            context: Some(context()),
            transfer_id: Some("transfer-1".into()),
            ordinal,
            offset: u64::from(ordinal),
            encoded_total: total,
            payload: vec![0xa5],
            final_chunk,
            object_sha256: digest.to_vec(),
        }
    }

    #[test]
    fn transfer_chunk_boundary_accepts_4096_and_rejects_4097() {
        let accepted_payload = vec![0xa5; MAX_TRANSFER_CHUNKS as usize];
        let accepted_digest = Sha256::digest(&accepted_payload);
        let mut accepted = TransferValidator::default();
        for ordinal in 0..MAX_TRANSFER_CHUNKS {
            accepted
                .observe(
                    &chunk(
                        ordinal,
                        u64::from(MAX_TRANSFER_CHUNKS),
                        &accepted_digest,
                        ordinal + 1 == MAX_TRANSFER_CHUNKS,
                    ),
                    &context(),
                )
                .unwrap();
        }
        assert_eq!(accepted.finish().unwrap().chunks, MAX_TRANSFER_CHUNKS);

        let rejected_total = u64::from(MAX_TRANSFER_CHUNKS) + 1;
        let rejected_digest = Sha256::digest(vec![0xa5; rejected_total as usize]);
        let mut rejected = TransferValidator::default();
        for ordinal in 0..MAX_TRANSFER_CHUNKS {
            rejected
                .observe(
                    &chunk(ordinal, rejected_total, &rejected_digest, false),
                    &context(),
                )
                .unwrap();
        }
        assert_eq!(
            rejected
                .observe(
                    &chunk(MAX_TRANSFER_CHUNKS, rejected_total, &rejected_digest, true,),
                    &context(),
                )
                .unwrap_err(),
            TransferValidationError::BoundsExceeded
        );
    }

    #[test]
    fn submission_digest_covers_the_immutable_envelope_but_not_rpc_context_or_itself() {
        let mut request = wire::SubmitJobRequest {
            context: Some(context()),
            submission: Some(wire::SubmissionReference {
                sequence: 7,
                envelope_sha256: vec![1; 32],
            }),
            owner: Some(wire::OwnerReference {
                kind: wire::OwnerKind::Open as i32,
                window_id: Some("window-1".into()),
                owner_id: Some("open-1".into()),
            }),
            session: None,
            operation_key: Some("lifecycle.open".into()),
            function_id: Some("parquet.recognize".into()),
            inline_private_json: br#"{"value":"first"}"#.to_vec(),
            staged_input: None,
            policy: None,
            source_reference: None,
            connection_revision: None,
            source_authority: None,
            query_settings_json: None,
            output_authority: None,
        };
        let first = submission_envelope_sha256(&request);
        request.context = Some(wire::CallContext {
            worker_epoch: Some("other-epoch".into()),
            connection_epoch: 99,
        });
        request.submission.as_mut().unwrap().envelope_sha256 = vec![2; 32];
        assert_eq!(first, submission_envelope_sha256(&request));
        request.inline_private_json = br#"{"value":"second"}"#.to_vec();
        assert_ne!(first, submission_envelope_sha256(&request));
    }
}
