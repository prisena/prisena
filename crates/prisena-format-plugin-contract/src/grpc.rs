//! Generated gRPC interface and fixed transport bounds for the private
//! host/Format Worker connection.

use sha2::{Digest, Sha256};

pub const CONTROL_ENCODED_MESSAGE_BYTES: usize = 64 * 1024;
/// Everything one result snapshot carries besides its result envelope, at
/// its widest, with protobuf framing: the Job, its progress and credential
/// request, revisions, timing and the rest of the result reference. The
/// Worker runtime's `the_widest_result_snapshot_fits_one_control_message`
/// test builds that snapshot as the Job channel does, encodes it and holds it
/// to this reserve.
pub const RESULT_SNAPSHOT_RESERVE_BYTES: usize = 4 * 1024;
/// The largest Query run or Generation result envelope (JSON): what one
/// control message leaves after [`RESULT_SNAPSHOT_RESERVE_BYTES`], so every
/// snapshot of a result fits one message (ADR-0168).
pub const MAX_RESULT_ENVELOPE_BYTES: usize =
    CONTROL_ENCODED_MESSAGE_BYTES - RESULT_SNAPSHOT_RESERVE_BYTES;
/// The largest private request a submit carries inline; the Host stages a
/// larger one on the bulk lane before it submits.
pub const MAX_INLINE_PRIVATE_REQUEST_BYTES: usize = 32 * 1024;
/// Everything a Query submit carries besides its inline private request and
/// its settings snapshot, at its widest, with protobuf framing. The tests
/// below encode that submit and hold it to this reserve.
pub const QUERY_SUBMIT_RESERVE_BYTES: usize = 8 * 1024;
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
/// One chunk of a Query Run's evidence segment (ADR-0181 decision 2): every
/// chunk but the last is exactly this long, and each is its own transfer.
pub const EVIDENCE_CHUNK_BYTES: u64 = 1024 * 1024;
/// The plan phases of one evidence segment, which the per-Run budget never
/// counts: bounded here instead, at the 16 MiB the V2 Results header that
/// held them before allowed. Each phase also keeps its own limits.
pub const MAX_EVIDENCE_PLAN_SECTION_BYTES: u64 = 16 * 1024 * 1024;
/// The widest per-Run metrics budget ADR-0181 decision 4 allows (512 MiB).
/// It counts every byte of a segment but its plan phases': the head, the
/// operator instances, observations and summaries, and the end record.
pub const MAX_RUN_METRICS_BUDGET_BYTES: u64 = 512 * 1024 * 1024;
/// The longest evidence segment: the widest per-Run budget plus the plan
/// phases' bound.
pub const MAX_EVIDENCE_SEGMENT_BYTES: u64 =
    MAX_RUN_METRICS_BUDGET_BYTES + MAX_EVIDENCE_PLAN_SECTION_BYTES;
/// The chunks of the longest evidence segment.
pub const MAX_EVIDENCE_CHUNKS: u32 =
    MAX_EVIDENCE_SEGMENT_BYTES.div_ceil(EVIDENCE_CHUNK_BYTES) as u32;

const _: () = {
    // A chunk is one ordinary transfer and one framed raw IPC response.
    assert!(EVIDENCE_CHUNK_BYTES <= MAX_TRANSFER_OBJECT_BYTES);
    assert!(EVIDENCE_CHUNK_BYTES <= crate::MAX_OPERATION_PRIVATE_PAYLOAD_BYTES as u64);
    assert!(
        EVIDENCE_CHUNK_BYTES.div_ceil(BULK_CHUNK_PAYLOAD_BYTES as u64)
            <= MAX_TRANSFER_CHUNKS as u64
    );
    assert!(MAX_EVIDENCE_SEGMENT_BYTES.div_ceil(EVIDENCE_CHUNK_BYTES) <= u32::MAX as u64);
};

/// The transport identity of an evidence segment of `encoded_bytes`, as a
/// result reference states it: between one byte and
/// [`MAX_EVIDENCE_SEGMENT_BYTES`], its chunk count exactly the bytes over
/// [`EVIDENCE_CHUNK_BYTES`] rounded up, and a 32-byte SHA-256.
pub fn valid_evidence_segment_reference(segment: &wire::EvidenceSegmentReference) -> bool {
    (1..=MAX_EVIDENCE_SEGMENT_BYTES).contains(&segment.encoded_bytes)
        && u64::from(segment.chunks) == segment.encoded_bytes.div_ceil(EVIDENCE_CHUNK_BYTES)
        && segment.segment_sha256.len() == 32
}

/// The length of chunk `ordinal` of a segment of `encoded_bytes`: the fixed
/// chunk length, or what remains for the last one. `None` past the segment.
pub fn evidence_chunk_bytes(encoded_bytes: u64, ordinal: u32) -> Option<u64> {
    let offset = u64::from(ordinal).checked_mul(EVIDENCE_CHUNK_BYTES)?;
    (offset < encoded_bytes).then(|| EVIDENCE_CHUNK_BYTES.min(encoded_bytes - offset))
}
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

/// The longest native sandbox token a source or output grant carries.
pub const MAX_SANDBOX_EXTENSION_BYTES: usize = 2_048;

/// An opaque UTF-8 sandbox token, preserved exactly as the Host issued it.
/// Nonempty, NUL-free and within [`MAX_SANDBOX_EXTENSION_BYTES`] in bytes;
/// whitespace and non-ASCII characters are not token delimiters.
pub fn valid_sandbox_extension(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_SANDBOX_EXTENSION_BYTES
        && !value.as_bytes().contains(&0)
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

// This generated type is nested in Debug-derived submit/request envelopes.
// Its bearer token and display paths must never reach those diagnostics.
impl std::fmt::Debug for wire::LocalSourceAuthority {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("LocalSourceAuthority([REDACTED])")
    }
}

// A captured copy's descriptor ticket is a bearer capability, and its server
// endpoint and path are display text that diagnostics never carry (ADR-0242).
impl std::fmt::Debug for wire::CapturedCopySourceAuthority {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("CapturedCopySourceAuthority([REDACTED])")
    }
}

// The descriptor ticket is a private bearer capability even though this frame
// contains no credentials. Keep nested JobRequest diagnostics redacted too.
impl std::fmt::Debug for wire::SupplyRangeChannelRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SupplyRangeChannelRequest([REDACTED])")
    }
}

impl std::fmt::Debug for wire::RangeSourceFacts {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("RangeSourceFacts([REDACTED])")
    }
}

pub const FILE_DESCRIPTOR_SET: &[u8] =
    tonic::include_file_descriptor_set!("prisena_format_worker_descriptor");

pub fn in_memory_job_policy_schema_sha256() -> String {
    crate::worker_job_policy_schema_sha256_v1().0
}

/// The encoded size of one lane message: what the lanes' message bounds
/// limit.
pub fn encoded_message_bytes(message: &impl prost::Message) -> usize {
    message.encoded_len()
}

/// Whether `submit` fits one control message as the Job channel sends it:
/// carrying `context`, under the widest request number. A submit that does
/// not would end the channel, so the Host refuses it before staging anything.
pub fn submit_fits_control_message(
    submit: &wire::SubmitJobRequest,
    context: &wire::CallContext,
) -> bool {
    encoded_message_bytes(&wire::JobRequest {
        request: u64::MAX,
        body: Some(wire::job_request::Body::Submit(Box::new(
            wire::SubmitJobRequest {
                context: Some(context.clone()),
                ..submit.clone()
            },
        ))),
    }) <= CONTROL_ENCODED_MESSAGE_BYTES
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

    #[test]
    fn range_supply_fits_the_control_lane_and_redacts_display_facts() {
        let supply = wire::SupplyRangeChannelRequest {
            context: Some(wire::CallContext {
                worker_epoch: Some("e".repeat(96)),
                connection_epoch: u64::MAX,
            }),
            job: Some(wire::JobReference {
                job_id: Some("j".repeat(128)),
            }),
            descriptor_ticket: Some("a".repeat(DESCRIPTOR_TICKET_BYTES)),
            source_reference: Some("s".repeat(96)),
            deadline_ns: u64::MAX,
            readiness_nonce: Some("n".repeat(128)),
            source: Some(wire::RangeSourceFacts {
                source_length: Some(u64::MAX),
                source_name: "n".repeat(1024),
                source_path: "display-path".repeat(682),
                source_revision: "r".repeat(1024),
                modified_at: "2026-11-19T00:00:00Z".into(),
            }),
        };
        assert!(crate::range_channel::valid_source_facts(
            supply.source.as_ref().unwrap()
        ));
        let request = wire::JobRequest {
            request: u64::MAX,
            body: Some(wire::job_request::Body::RangeChannel(Box::new(supply))),
        };
        assert!(encoded_message_bytes(&request) <= CONTROL_ENCODED_MESSAGE_BYTES);
        let debug = format!("{request:?}");
        assert!(debug.contains("SupplyRangeChannelRequest([REDACTED])"));
        assert!(!debug.contains("display-path"));
    }

    #[test]
    fn native_local_capability_round_trips_but_nested_debug_is_redacted() {
        use prost::Message;
        let source = wire::SourceAuthority {
            source_reference: Some("source-table".into()),
            scope: Some(wire::source_authority::Scope::Local(
                wire::LocalSourceAuthority {
                    form: wire::LocalSourceForm::TableRoot as i32,
                    canonical_path: b"/native-only-path-sentinel".to_vec(),
                    canonical_metadata_path: Vec::new(),
                    descriptor_ticket: Some("a".repeat(32)),
                    sandbox_extension: Some(
                        "dummy-source-token-sentinel /tmp/a b/列%2F#?\n".into(),
                    ),
                },
            )),
        };
        let decoded = wire::SourceAuthority::decode(source.encode_to_vec().as_slice()).unwrap();
        let Some(wire::source_authority::Scope::Local(local)) = decoded.scope else {
            panic!("decoded local authority");
        };
        assert_eq!(
            local.sandbox_extension.as_deref(),
            Some("dummy-source-token-sentinel /tmp/a b/列%2F#?\n")
        );
        let debug = format!("{source:?}");
        assert!(debug.contains("LocalSourceAuthority([REDACTED])"));
        assert!(!debug.contains("dummy-source-token-sentinel"));
        assert!(!debug.contains("native-only-path-sentinel"));
    }

    #[test]
    fn sandbox_extension_shape_matches_bounded_c_string_transport() {
        for token in [
            "opaque-token",
            "opaque token 列 %2F#?",
            "opaque\ttoken\n列\u{1f}\u{7f}",
        ] {
            assert!(valid_sandbox_extension(token));
            assert_eq!(
                std::ffi::CString::new(token).unwrap().as_bytes(),
                token.as_bytes()
            );
        }
        assert!(valid_sandbox_extension(
            &"x".repeat(MAX_SANDBOX_EXTENSION_BYTES)
        ));
        // Count UTF-8 bytes, not Unicode scalar values.
        assert!(valid_sandbox_extension(
            &"é".repeat(MAX_SANDBOX_EXTENSION_BYTES / 2)
        ));
        assert!(!valid_sandbox_extension(
            &("é".repeat(MAX_SANDBOX_EXTENSION_BYTES / 2) + "x")
        ));
        for token in ["", "\0", "opaque\0tail"] {
            assert!(!valid_sandbox_extension(token));
        }
        assert!(!valid_sandbox_extension(
            &"x".repeat(MAX_SANDBOX_EXTENSION_BYTES + 1)
        ));
    }

    fn context() -> wire::CallContext {
        wire::CallContext {
            worker_epoch: Some("worker-epoch".into()),
            connection_epoch: 1,
        }
    }

    /// A wire identity of exactly `bytes` bytes.
    fn widest_id(prefix: &str, bytes: usize) -> String {
        format!("{prefix}{}", "9".repeat(bytes - prefix.len()))
    }

    fn widest_context() -> wire::CallContext {
        wire::CallContext {
            worker_epoch: Some(widest_id("epoch-", crate::MAX_PROCESS_EPOCH_BYTES)),
            connection_epoch: u64::MAX,
        }
    }

    /// Every Job policy value at its widest encoding.
    fn widest_policy() -> wire::JobPolicySnapshot {
        let policy = crate::WorkerJobPolicyV1 {
            credential_wait_seconds: u64::MAX,
            cancel_drain_seconds: u64::MAX,
            query_execution_seconds: Some(u64::MAX),
            generate_execution_seconds: Some(u64::MAX),
            result_rows: u64::MAX,
            result_batch_summaries: u64::MAX,
            result_cell_characters: u64::MAX,
            result_payload_mib: u64::MAX,
            unclaimed_result_seconds: u64::MAX,
            run_metrics_mib: u64::MAX,
            open_read: crate::WorkerOpenReadPolicyV1 {
                session_retained_mib: u64::MAX,
                process_retained_mib: u64::MAX,
                process_sessions: u64::MAX,
                open_deadline_seconds: u64::MAX,
                evidence_window_rows: u64::MAX,
            },
        };
        wire::JobPolicySnapshot {
            settings_revision: Some(widest_id("revision-", 128)),
            policy_schema_sha256: Some("f".repeat(64)),
            values: crate::encode_worker_job_policy_v1(policy),
        }
    }

    /// A submit with every field a submit of any class carries at its widest,
    /// beside the inline request, the settings and the authorities given.
    fn widest_submit(
        inline_private_json: Vec<u8>,
        query_settings_json: Option<Vec<u8>>,
        source_authority: Option<wire::SourceAuthority>,
        output_authority: Option<wire::DelegatedOutputAuthority>,
    ) -> wire::SubmitJobRequest {
        wire::SubmitJobRequest {
            context: None,
            owner: Some(wire::OwnerReference {
                kind: wire::OwnerKind::Generation as i32,
                window_id: Some(widest_id("window-", 96)),
                owner_id: Some(widest_id("owner-", 96)),
            }),
            session: Some(wire::SessionReference {
                session_id: Some(widest_id("session-", 96)),
            }),
            operation_key: Some(widest_id("operation-", crate::MAX_OPERATION_KEY_BYTES)),
            function_id: Some(format!(
                "format.{}",
                "f".repeat(crate::MAX_FUNCTION_ID_BYTES - "format.".len())
            )),
            inline_private_json,
            staged_input: Some(wire::TransferReference {
                transfer_id: Some(widest_id("input-", 96)),
                encoded_bytes: u64::MAX,
                object_sha256: vec![0xff; 32],
            }),
            policy: Some(widest_policy()),
            source_reference: Some(widest_id("source-", 96)),
            connection_revision: Some(widest_id("revision-", 96)),
            source_authority,
            query_settings_json,
            output_authority,
        }
    }

    /// The control message the Job channel sends for `submit`.
    fn submit_message_bytes(submit: &wire::SubmitJobRequest) -> usize {
        encoded_message_bytes(&wire::JobRequest {
            request: u64::MAX,
            body: Some(wire::job_request::Body::Submit(Box::new(
                wire::SubmitJobRequest {
                    context: Some(widest_context()),
                    ..submit.clone()
                },
            ))),
        })
    }

    /// A Query submit carries the widest inline request beside the widest
    /// settings snapshot in one control message, with the rest of the submit
    /// inside its reserve; past the message bound, the Host refuses it.
    #[test]
    fn a_query_submit_at_its_bounds_fits_one_control_message() {
        let submit = widest_submit(
            vec![b'x'; MAX_INLINE_PRIVATE_REQUEST_BYTES],
            Some(vec![b'x'; crate::MAX_QUERY_SETTINGS_SNAPSHOT_BYTES]),
            None,
            None,
        );
        assert!(submit_fits_control_message(&submit, &widest_context()));
        let bytes = submit_message_bytes(&submit);
        let rest =
            bytes - MAX_INLINE_PRIVATE_REQUEST_BYTES - crate::MAX_QUERY_SETTINGS_SNAPSHOT_BYTES;
        assert!(
            rest <= QUERY_SUBMIT_RESERVE_BYTES,
            "the rest of a Query submit takes {rest} bytes"
        );
        println!("widest Query submit: {bytes} bytes, {rest} beside its request and settings");

        let past = widest_submit(
            vec![b'x'; MAX_INLINE_PRIVATE_REQUEST_BYTES],
            Some(vec![
                b'x';
                CONTROL_ENCODED_MESSAGE_BYTES
                    - MAX_INLINE_PRIVATE_REQUEST_BYTES
            ]),
            None,
            None,
        );
        assert!(submit_message_bytes(&past) > CONTROL_ENCODED_MESSAGE_BYTES);
        assert!(!submit_fits_control_message(&past, &widest_context()));
    }

    /// An Open's source authority and a Generation's output authority, each
    /// at its widest beside the widest inline request, fit one message.
    #[test]
    fn authorities_at_their_bounds_fit_one_control_message() {
        let local = wire::SourceAuthority {
            source_reference: Some(widest_id("source-", 96)),
            scope: Some(wire::source_authority::Scope::Local(
                wire::LocalSourceAuthority {
                    form: wire::LocalSourceForm::TableRootWithMetadata as i32,
                    canonical_path: vec![b'p'; crate::MAX_SOURCE_PATH_BYTES],
                    canonical_metadata_path: vec![b'm'; crate::MAX_SOURCE_PATH_BYTES],
                    descriptor_ticket: Some("a".repeat(DESCRIPTOR_TICKET_BYTES)),
                    sandbox_extension: Some("e".repeat(MAX_SANDBOX_EXTENSION_BYTES)),
                },
            )),
        };
        let remote = wire::SourceAuthority {
            source_reference: Some(widest_id("source-", 96)),
            scope: Some(wire::source_authority::Scope::Remote(Box::new(
                wire::RemoteSourceAuthority {
                    connection_id: Some(widest_id("connection-", 128)),
                    connection_revision: Some(widest_id("revision-", 128)),
                    credential_binding_id: Some(widest_id("binding-", 128)),
                    mount_id: Some(widest_id("mount-", 128)),
                    endpoint: Some(wire::RemoteEndpoint {
                        kind: Some(wire::remote_endpoint::Kind::Custom(wire::CustomEndpoint {
                            base_url: Some("u".repeat(crate::MAX_REMOTE_ENDPOINT_BYTES)),
                            signing_region: Some("r".repeat(128)),
                            default_bucket_region: Some("r".repeat(128)),
                        })),
                    }),
                    addressing: wire::RemoteAddressing::VirtualHostedStyle as i32,
                    transport: wire::RemoteTransportSecurity::HttpsSystemTrust as i32,
                    region_binding: Some(wire::RemoteRegionBinding {
                        kind: Some(wire::remote_region_binding::Kind::Fixed(
                            wire::FixedRegion {
                                region: Some("r".repeat(128)),
                            },
                        )),
                    }),
                    bucket: Some("b".repeat(crate::MAX_REMOTE_LOCATION_BYTES)),
                    authorized_prefix: Some("p".repeat(crate::MAX_REMOTE_LOCATION_BYTES)),
                    selection_kind: wire::RemoteSelectionKind::Table as i32,
                    selected_key: Some("k".repeat(crate::MAX_REMOTE_LOCATION_BYTES)),
                },
            ))),
        };
        let output = wire::DelegatedOutputAuthority {
            authority_id: Some(widest_id("authority-", 128)),
            owner_window_id: Some(widest_id("window-", 128)),
            generation_id: Some(widest_id("generation-", 128)),
            worker_group_id: Some(widest_id("worker-", 128)),
            process_epoch: Some(widest_id("epoch-", 128)),
            function_id: Some(widest_id("function-", crate::MAX_FUNCTION_ID_BYTES)),
            operation_key: Some(widest_id("operation-", crate::MAX_OPERATION_KEY_BYTES)),
            canonical_parent: vec![b'p'; crate::MAX_SOURCE_PATH_BYTES],
            parent_device: u64::MAX,
            parent_inode: u64::MAX,
            child_name: Some("c".repeat(crate::MAX_GENERATION_CHILD_NAME_BYTES)),
            descriptor_ticket: Some("a".repeat(DESCRIPTOR_TICKET_BYTES)),
            sandbox_extension: Some("x".repeat(MAX_SANDBOX_EXTENSION_BYTES)),
        };
        let widest_endpoint = format!(
            "ftps://{}",
            "h".repeat(
                crate::captured_copy::MAX_CAPTURED_COPY_ENDPOINT_DISPLAY_BYTES - "ftps://".len()
            )
        );
        let captured_copy = wire::SourceAuthority {
            source_reference: Some(widest_id("source-", 96)),
            scope: Some(wire::source_authority::Scope::CapturedCopy(Box::new(
                wire::CapturedCopySourceAuthority {
                    descriptor_ticket: Some("a".repeat(DESCRIPTOR_TICKET_BYTES)),
                    protocol: wire::CapturedCopyProtocol::Ftps as i32,
                    endpoint_display: Some(widest_endpoint.clone()),
                    path_display: Some(format!(
                        "{widest_endpoint}/{}",
                        "p".repeat(
                            crate::captured_copy::MAX_CAPTURED_COPY_SERVER_PATH_DISPLAY_BYTES - 1
                        )
                    )),
                    size: u64::MAX,
                    content_sha256: vec![0xff; 32],
                    server_modified_unix_seconds: Some(i64::MIN),
                    server_modified_nanoseconds: u32::MAX,
                    server_modified_precision: wire::CapturedCopyTimePrecision::Nanoseconds as i32,
                    capture_started_unix_millis: Some(u64::MAX),
                    capture_completed_unix_millis: Some(u64::MAX),
                    checks: vec![
                        wire::CapturedCopyCheck::SizeAndModifiedTimeUnchanged as i32,
                        wire::CapturedCopyCheck::OpenHandleAgreed as i32,
                        wire::CapturedCopyCheck::EndOfFileAtSize as i32,
                        wire::CapturedCopyCheck::AuthenticatedStreamEnd as i32,
                        wire::CapturedCopyCheck::UniqueFactUnchanged as i32,
                    ],
                    length_basis: wire::CapturedCopyLengthBasis::StreamEnd as i32,
                },
            ))),
        };
        let inline = || vec![b'x'; MAX_INLINE_PRIVATE_REQUEST_BYTES];
        for (class, submit) in [
            (
                "local Open",
                widest_submit(inline(), None, Some(local), None),
            ),
            (
                "remote Open",
                widest_submit(inline(), None, Some(remote), None),
            ),
            (
                "captured-copy Open",
                widest_submit(inline(), None, Some(captured_copy), None),
            ),
            (
                "Generation",
                widest_submit(inline(), None, None, Some(output)),
            ),
        ] {
            let bytes = submit_message_bytes(&submit);
            assert!(
                submit_fits_control_message(&submit, &widest_context()),
                "the widest {class} submit takes {bytes} bytes"
            );
            println!("widest {class} submit: {bytes} bytes");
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

    /// An evidence segment reference states its exact chunk geometry, and
    /// every chunk but the last is exactly one evidence chunk long.
    #[test]
    fn evidence_segment_geometry_is_exact() {
        assert_eq!(MAX_EVIDENCE_CHUNKS, 528);
        let segment =
            |encoded_bytes: u64, chunks: u32, digest: usize| wire::EvidenceSegmentReference {
                encoded_bytes,
                chunks,
                segment_sha256: vec![0; digest],
            };
        for (encoded_bytes, chunks) in [
            (1, 1),
            (EVIDENCE_CHUNK_BYTES, 1),
            (EVIDENCE_CHUNK_BYTES + 1, 2),
            (MAX_EVIDENCE_SEGMENT_BYTES, MAX_EVIDENCE_CHUNKS),
        ] {
            assert!(valid_evidence_segment_reference(&segment(
                encoded_bytes,
                chunks,
                32
            )));
        }
        for refused in [
            segment(0, 0, 32),
            segment(1, 0, 32),
            segment(1, 2, 32),
            segment(EVIDENCE_CHUNK_BYTES + 1, 1, 32),
            segment(MAX_EVIDENCE_SEGMENT_BYTES + 1, MAX_EVIDENCE_CHUNKS + 1, 32),
            segment(1, 1, 31),
            segment(1, 1, 33),
        ] {
            assert!(
                !valid_evidence_segment_reference(&refused),
                "accepted {refused:?}"
            );
        }
        let encoded = 2 * EVIDENCE_CHUNK_BYTES + 7;
        assert_eq!(evidence_chunk_bytes(encoded, 0), Some(EVIDENCE_CHUNK_BYTES));
        assert_eq!(evidence_chunk_bytes(encoded, 1), Some(EVIDENCE_CHUNK_BYTES));
        assert_eq!(evidence_chunk_bytes(encoded, 2), Some(7));
        assert_eq!(evidence_chunk_bytes(encoded, 3), None);
        assert_eq!(evidence_chunk_bytes(EVIDENCE_CHUNK_BYTES, 1), None);
        assert_eq!(
            evidence_chunk_bytes(u64::MAX, u32::MAX),
            Some(EVIDENCE_CHUNK_BYTES)
        );
    }
}
