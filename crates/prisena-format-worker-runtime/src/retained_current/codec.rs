//! Fixed retained unary syntax and zero-copy response framing. The caller must
//! resolve the real stream/current before invoking this allocation-free codec.
use super::Error;
use prisena_format_plugin_contract::{
    grpc::valid_wire_id,
    native_protobuf_view::{Fields, require_singular},
};

pub use prisena_format_plugin_contract::retained_current::NativeRetainedOperationKind as NativeRetainedCodec;
#[derive(Clone, Copy)]
pub(crate) struct ContextView<'a> {
    pub epoch: &'a str,
    pub connection: u64,
}
#[derive(Clone, Copy)]
pub(crate) struct PolicyView<'a> {
    pub revision: &'a str,
    pub schema: &'a str,
    pub control_seconds: u64,
    pub transfer_seconds: u64,
}
#[derive(Clone, Copy)]
pub(crate) struct ResultView<'a> {
    pub context: ContextView<'a>,
    pub job: &'a str,
    pub result: &'a str,
    pub encoded_bytes: u64,
    pub sha: &'a [u8],
    pub session: &'a str,
    pub policy: PolicyView<'a>,
}
pub(crate) enum RequestView<'a> {
    Projection {
        context: ContextView<'a>,
        session: &'a str,
        operation: &'a str,
        private: &'a [u8],
        transfer: &'a str,
    },
    Fetch {
        context: ContextView<'a>,
        result: ResultView<'a>,
        transfer: &'a str,
    },
}
fn syntax<T>(
    value: Result<T, prisena_format_plugin_contract::native_protobuf_view::Error>,
) -> Result<T, Error> {
    value.map_err(|_| Error::RawBody)
}
fn id(value: &str) -> Result<&str, Error> {
    if valid_wire_id(value, 128) {
        Ok(value)
    } else {
        Err(Error::Identity)
    }
}
fn fields<'a>(
    raw: &'a [u8],
    mut visit: impl FnMut(
        prisena_format_plugin_contract::native_protobuf_view::Field<'a>,
    ) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut fields = syntax(Fields::new(raw))?;
    let mut seen = 0;
    while let Some(field) = syntax(fields.next_field())? {
        syntax(require_singular(&mut seen, field.number))?;
        visit(field)?;
    }
    Ok(())
}
fn context(raw: &[u8]) -> Result<ContextView<'_>, Error> {
    let mut epoch = None;
    let mut connection = 0;
    fields(raw, |field| {
        match field.number {
            1 => epoch = Some(id(syntax(field.text())?)?),
            2 => connection = syntax(field.varint())?,
            _ => return Err(Error::RawBody),
        }
        Ok(())
    })?;
    if connection == 0 {
        return Err(Error::Identity);
    }
    Ok(ContextView {
        epoch: epoch.ok_or(Error::Identity)?,
        connection,
    })
}
fn reference(raw: &[u8]) -> Result<&str, Error> {
    let mut value = None;
    fields(raw, |field| {
        if field.number != 1 {
            return Err(Error::RawBody);
        }
        value = Some(id(syntax(field.text())?)?);
        Ok(())
    })?;
    value.ok_or(Error::Identity)
}
fn policy(raw: &[u8]) -> Result<PolicyView<'_>, Error> {
    let mut revision = None;
    let mut schema = None;
    let mut control = None;
    let mut transfer = None;
    let mut fields = syntax(Fields::new(raw))?;
    let mut seen = 0;
    while let Some(field) = syntax(fields.next_field())? {
        if field.number != 3 {
            syntax(require_singular(&mut seen, field.number))?;
        }
        match field.number {
            1 => revision = Some(syntax(field.text())?),
            2 => schema = Some(syntax(field.text())?),
            3 => {
                let mut key = None;
                let mut value = None;
                self::fields(syntax(field.bytes())?, |part| {
                    match part.number {
                        1 => key = Some(syntax(part.text())?),
                        2 => value = Some(syntax(part.varint())?),
                        _ => return Err(Error::RawBody),
                    }
                    Ok(())
                })?;
                let value = value.ok_or(Error::RawBody)?;
                let slot = match key {
                    Some("controlTimeoutSeconds") => &mut control,
                    Some("transferTimeoutSeconds") => &mut transfer,
                    _ => return Err(Error::RawBody),
                };
                if slot.replace(value).is_some() {
                    return Err(Error::RawBody);
                }
            }
            _ => return Err(Error::RawBody),
        }
    }
    Ok(PolicyView {
        revision: revision.ok_or(Error::RawBody)?,
        schema: schema.ok_or(Error::RawBody)?,
        control_seconds: control.ok_or(Error::RawBody)?,
        transfer_seconds: transfer.ok_or(Error::RawBody)?,
    })
}
fn result(raw: &[u8]) -> Result<ResultView<'_>, Error> {
    let mut context = None;
    let mut job = None;
    let mut result = None;
    let mut encoded_bytes = 0;
    let mut sha = &[][..];
    let mut session = None;
    let mut policy = None;
    fields(raw, |field| {
        match field.number {
            1 => context = Some(self::context(syntax(field.bytes())?)?),
            2 => job = Some(reference(syntax(field.bytes())?)?),
            3 => result = Some(id(syntax(field.text())?)?),
            5 => encoded_bytes = syntax(field.varint())?,
            6 => sha = syntax(field.bytes())?,
            7 => session = Some(reference(syntax(field.bytes())?)?),
            8 => policy = Some(self::policy(syntax(field.bytes())?)?),
            // Native Open has no Query/Generate/evidence segment. Refuse these
            // before any transfer count, DTO, callback or owned error exists.
            _ => return Err(Error::RawBody),
        }
        Ok(())
    })?;
    if sha.len() != 32 {
        return Err(Error::RawBody);
    }
    Ok(ResultView {
        context: context.ok_or(Error::RawBody)?,
        job: job.ok_or(Error::RawBody)?,
        result: result.ok_or(Error::RawBody)?,
        encoded_bytes,
        sha,
        session: session.ok_or(Error::RawBody)?,
        policy: policy.ok_or(Error::RawBody)?,
    })
}
/// Actual native inline/control envelope source limits, independent from the
/// larger frozen declaration's logical private payload maximum.
pub(crate) fn native_request_bounds(
    kind: NativeRetainedCodec,
    declared: usize,
) -> Result<(usize, usize), Error> {
    fn vlen(mut value: usize) -> usize {
        let mut bytes = 1;
        while value >= 128 {
            value >>= 7;
            bytes += 1;
        }
        bytes
    }
    fn blob(size: usize) -> Result<usize, Error> {
        size.checked_add(vlen(size))
            .and_then(|n| n.checked_add(1))
            .ok_or(Error::Capacity)
    }
    if declared == 0
        || declared > prisena_format_plugin_contract::MAX_OPERATION_PRIVATE_PAYLOAD_BYTES as usize
    {
        return Err(Error::Capacity);
    }
    let private =
        declared.min(prisena_format_plugin_contract::grpc::MAX_INLINE_PRIVATE_REQUEST_BYTES);
    // All source ID fields are at most128 by the independent v2 grammar.
    let id = blob(128)?;
    let context = id.checked_add(11).ok_or(Error::Capacity)?; // actualu64 field tag+10
    let context_outer = blob(context)?;
    let reference_outer = blob(id)?;
    let encoded = match kind {
        NativeRetainedCodec::Projection => [context_outer, reference_outer, id, blob(private)?, id]
            .into_iter()
            .try_fold(0usize, |sum, n| sum.checked_add(n).ok_or(Error::Capacity))?,
        NativeRetainedCodec::FetchResult => {
            // Canonical admitted CallPolicy: settings-u64 revision≤29, schema64,
            // exactly two named unsigned values under actual60/300 sourcebounds.
            let control = blob("controlTimeoutSeconds".len())?
                .checked_add(2)
                .ok_or(Error::Capacity)?;
            let transfer = blob("transferTimeoutSeconds".len())?
                .checked_add(3)
                .ok_or(Error::Capacity)?;
            let policy = [blob(29)?, blob(64)?, blob(control)?, blob(transfer)?]
                .into_iter()
                .try_fold(0usize, |sum, n| sum.checked_add(n).ok_or(Error::Capacity))?;
            let result = [
                context_outer,
                reference_outer,
                id,
                11,
                blob(32)?,
                reference_outer,
                blob(policy)?,
            ]
            .into_iter()
            .try_fold(0usize, |sum, n| sum.checked_add(n).ok_or(Error::Capacity))?;
            [context_outer, blob(result)?, id]
                .into_iter()
                .try_fold(0usize, |sum, n| sum.checked_add(n).ok_or(Error::Capacity))?
        }
    };
    if encoded > prisena_format_plugin_contract::grpc::CONTROL_ENCODED_MESSAGE_BYTES {
        return Err(Error::Capacity);
    }
    Ok((private, encoded))
}
pub(crate) fn validation_layout() -> std::alloc::Layout {
    std::alloc::Layout::new::<RequestView<'static>>()
}
pub(crate) fn decode(raw: &[u8], codec: NativeRetainedCodec) -> Result<RequestView<'_>, Error> {
    let mut context = None;
    let mut session = None;
    let mut operation = None;
    let mut private = &[][..];
    let mut transfer = None;
    let mut result = None;
    fields(raw, |field| {
        match (codec, field.number) {
            (_, 1) => context = Some(self::context(syntax(field.bytes())?)?),
            (NativeRetainedCodec::Projection, 2) => {
                session = Some(reference(syntax(field.bytes())?)?)
            }
            (NativeRetainedCodec::Projection, 3) => operation = Some(id(syntax(field.text())?)?),
            (NativeRetainedCodec::Projection, 5) => {
                let bytes = syntax(field.bytes())?;
                if bytes.len()
                    > prisena_format_plugin_contract::grpc::MAX_INLINE_PRIVATE_REQUEST_BYTES
                {
                    return Err(Error::Capacity);
                }
                private = bytes;
            }
            (NativeRetainedCodec::Projection, 7) | (NativeRetainedCodec::FetchResult, 3) => {
                transfer = Some(id(syntax(field.text())?)?)
            }
            (NativeRetainedCodec::FetchResult, 2) => {
                result = Some(self::result(syntax(field.bytes())?)?)
            }
            _ => return Err(Error::RawBody),
        }
        Ok(())
    })?;
    let context = context.ok_or(Error::RawBody)?;
    let transfer = transfer.ok_or(Error::RawBody)?;
    Ok(match codec {
        NativeRetainedCodec::Projection => RequestView::Projection {
            context,
            session: session.ok_or(Error::RawBody)?,
            operation: operation.ok_or(Error::RawBody)?,
            private,
            transfer,
        },
        NativeRetainedCodec::FetchResult => RequestView::Fetch {
            context,
            result: result.ok_or(Error::RawBody)?,
            transfer,
        },
    })
}
impl RequestView<'_> {
    pub(crate) fn validate_frame(
        &self,
        frame: &prisena_format_plugin_contract::retained_current::Frame<'_>,
    ) -> Result<(), Error> {
        let (context, session, transfer, operation) = match self {
            Self::Projection {
                context,
                session,
                transfer,
                operation,
                ..
            } => (context, *session, *transfer, Some(*operation)),
            Self::Fetch {
                context,
                result,
                transfer,
            } => {
                if result.context.epoch != context.epoch
                    || result.context.connection != context.connection
                {
                    return Err(Error::Identity);
                }
                (context, result.session, *transfer, None)
            }
        };
        if context.epoch != frame.worker_epoch
            || context.connection != frame.connection_epoch
            || session != frame.session
            || transfer != frame.transfer
            || operation.is_some_and(|operation| operation != frame.operation)
        {
            return Err(Error::Identity);
        }
        Ok(())
    }
}

pub(crate) const ENVELOPE_PREFIX_CAPACITY: usize = 1024;
pub(crate) const ENVELOPE_SUFFIX_CAPACITY: usize = 40;
pub(crate) const ENVELOPE_IPC_CAPACITY: usize = ENVELOPE_PREFIX_CAPACITY + ENVELOPE_SUFFIX_CAPACITY;
pub(crate) struct Envelope {
    pub prefix: [u8; ENVELOPE_PREFIX_CAPACITY],
    pub prefix_len: usize,
    pub suffix: [u8; ENVELOPE_SUFFIX_CAPACITY],
    pub suffix_len: usize,
}
struct Writer<'a> {
    bytes: &'a mut [u8],
    used: usize,
}
impl Writer<'_> {
    fn byte(&mut self, value: u8) -> Result<(), Error> {
        *self.bytes.get_mut(self.used).ok_or(Error::Capacity)? = value;
        self.used += 1;
        Ok(())
    }
    fn varint(&mut self, mut value: u64) -> Result<(), Error> {
        while value >= 128 {
            self.byte((value as u8) | 128)?;
            value >>= 7;
        }
        self.byte(value as u8)
    }
    fn field(&mut self, field: u8, value: u64) -> Result<(), Error> {
        if value != 0 {
            self.varint(u64::from(field) << 3)?;
            self.varint(value)?;
        }
        Ok(())
    }
    fn bytes(&mut self, field: u8, value: &[u8]) -> Result<(), Error> {
        self.varint((u64::from(field) << 3) | 2)?;
        self.varint(value.len() as u64)?;
        let end = self.used.checked_add(value.len()).ok_or(Error::Capacity)?;
        self.bytes
            .get_mut(self.used..end)
            .ok_or(Error::Capacity)?
            .copy_from_slice(value);
        self.used = end;
        Ok(())
    }
}
fn varint_len(mut value: u64) -> usize {
    let mut n = 1;
    while value >= 128 {
        value >>= 7;
        n += 1;
    }
    n
}
/// Encodes the exact generated TransferChunk and optional ProjectionChunk
/// wrapper, plus its gRPC five-byte envelope, without constructing protobuf
/// Strings/Vecs or copying a payload. Caller prepays this fixed work layout.
pub(crate) fn envelope(
    frame: &prisena_format_plugin_contract::retained_current::Frame<'_>,
    codec: NativeRetainedCodec,
    geometry: (u32, usize, usize, usize, bool),
    sha: &[u8; 32],
) -> Result<Envelope, Error> {
    let (ordinal, offset, total, length, last) = geometry;
    let mut value = Envelope {
        prefix: [0; 1024],
        prefix_len: 0,
        suffix: [0; 40],
        suffix_len: 0,
    };
    let mut context = [0; 148];
    let mut context_writer = Writer {
        bytes: &mut context,
        used: 0,
    };
    context_writer.bytes(1, frame.worker_epoch.as_bytes())?;
    context_writer.field(2, frame.connection_epoch)?;
    let context_len = context_writer.used;
    let start = if codec == NativeRetainedCodec::Projection {
        10
    } else {
        5
    };
    let mut prefix = Writer {
        bytes: &mut value.prefix[start..],
        used: 0,
    };
    prefix.bytes(1, &context[..context_len])?;
    prefix.bytes(2, frame.transfer.as_bytes())?;
    prefix.field(3, u64::from(ordinal))?;
    prefix.field(4, offset as u64)?;
    prefix.field(5, total as u64)?;
    if length != 0 {
        prefix.varint(50)?;
        prefix.varint(length as u64)?;
    }
    let chunk_prefix_len = prefix.used;
    let mut suffix = Writer {
        bytes: &mut value.suffix,
        used: 0,
    };
    suffix.field(7, u64::from(last))?;
    suffix.bytes(8, sha)?;
    value.suffix_len = suffix.used;
    let chunk_len = chunk_prefix_len
        .checked_add(length)
        .and_then(|n| n.checked_add(value.suffix_len))
        .ok_or(Error::Capacity)?;
    let outer_len = if codec == NativeRetainedCodec::Projection {
        let wrapper = 1 + varint_len(chunk_len as u64);
        let from = 5 + wrapper;
        value
            .prefix
            .copy_within(start..start + chunk_prefix_len, from);
        let mut writer = Writer {
            bytes: &mut value.prefix[5..from],
            used: 0,
        };
        writer.varint(18)?;
        writer.varint(chunk_len as u64)?;
        value.prefix_len = from + chunk_prefix_len;
        wrapper + chunk_len
    } else {
        value.prefix_len = 5 + chunk_prefix_len;
        chunk_len
    };
    value.prefix[0] = 0;
    value.prefix[1..5].copy_from_slice(
        &u32::try_from(outer_len)
            .map_err(|_| Error::Capacity)?
            .to_be_bytes(),
    );
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_format_plugin_contract::grpc_wire::*;
    use prost::Message;
    fn frame() -> prisena_format_plugin_contract::retained_current::Frame<'static> {
        prisena_format_plugin_contract::retained_current::Frame {
            kind: prisena_format_plugin_contract::retained_current::Kind::Prepare,
            ordinal: 0,
            worker_epoch: "worker",
            window: "window",
            operation: "parquet.outline",
            session: "session",
            transfer: "projection-7-1",
            current_nonce: [1; 32],
            current_profile_digest: [2; 32],
            absolute_deadline_ns: u64::MAX,
            encoded_request_bytes: 0,
            encoded_request_sha256: [0; 32],
            live_predebited_bytes: 1,
            ipc_predebited_bytes: 1,
            connection_epoch: 7,
            reserved_stream_id: 3,
        }
    }
    #[test]
    fn actual_fixed_output_envelopes_match_generated_protobuf_for_empty_and_full_bulk_chunks() {
        for codec in [
            NativeRetainedCodec::FetchResult,
            NativeRetainedCodec::Projection,
        ] {
            for length in [
                0,
                1,
                127,
                128,
                prisena_format_plugin_contract::grpc::BULK_CHUNK_PAYLOAD_BYTES,
            ] {
                let payload = vec![9; length];
                let expected = TransferChunk {
                    context: Some(CallContext {
                        worker_epoch: Some("worker".into()),
                        connection_epoch: 7,
                    }),
                    transfer_id: Some("projection-7-1".into()),
                    ordinal: 3,
                    offset: 7,
                    encoded_total: (length + 7) as u64,
                    payload: payload.clone(),
                    final_chunk: true,
                    object_sha256: vec![4; 32],
                };
                let encoded = match codec {
                    NativeRetainedCodec::FetchResult => expected.encode_to_vec(),
                    NativeRetainedCodec::Projection => ProjectionChunk {
                        transfer: Some(expected),
                    }
                    .encode_to_vec(),
                };
                let actual =
                    envelope(&frame(), codec, (3, 7, length + 7, length, true), &[4; 32]).unwrap();
                let mut bytes = actual.prefix[..actual.prefix_len].to_vec();
                bytes.extend_from_slice(&payload);
                bytes.extend_from_slice(&actual.suffix[..actual.suffix_len]);
                assert_eq!(bytes[0], 0);
                assert_eq!(&bytes[1..5], &(encoded.len() as u32).to_be_bytes());
                assert_eq!(&bytes[5..], encoded);
            }
        }
    }
    #[test]
    fn actual_retained_unary_decoder_preserves_tuple_policy_and_rejects_partial_foreign_unknown_and_staged()
     {
        let context = CallContext {
            worker_epoch: Some("worker".into()),
            connection_epoch: 7,
        };
        let projection = ProjectRetainedRequest {
            context: Some(context.clone()),
            session: Some(SessionReference {
                session_id: Some("session".into()),
            }),
            operation_key: Some("parquet.outline".into()),
            inline_private_json: b"{\"offset\":0}".to_vec(),
            staged_input: None,
            transfer_id: Some("projection-7-1".into()),
        };
        let raw = projection.encode_to_vec();
        let view = decode(&raw, NativeRetainedCodec::Projection).unwrap();
        view.validate_frame(&frame()).unwrap();
        let mut foreign = frame();
        foreign.session = "other";
        assert_eq!(view.validate_frame(&foreign), Err(Error::Identity));
        for end in 0..raw.len() {
            assert!(decode(&raw[..end], NativeRetainedCodec::Projection).is_err());
        }
        let mut duplicate = raw.clone();
        duplicate.extend_from_slice(&[58, 0]);
        assert!(decode(&duplicate, NativeRetainedCodec::Projection).is_err());
        let mut staged = projection;
        staged.staged_input = Some(TransferReference::default());
        assert!(decode(&staged.encode_to_vec(), NativeRetainedCodec::Projection).is_err());
        let fetch = FetchResultRequest {
            context: Some(context.clone()),
            result: Some(ResultReference {
                context: Some(context),
                job: Some(JobReference {
                    job_id: Some("job".into()),
                }),
                result_id: Some("result".into()),
                encoded_bytes: 123,
                object_sha256: vec![3; 32],
                published_session: Some(SessionReference {
                    session_id: Some("session".into()),
                }),
                call_policy: Some(CallPolicySnapshot {
                    settings_revision: Some("settings-1".into()),
                    policy_schema_sha256: Some("schema".into()),
                    values: prisena_format_plugin_contract::encode_worker_call_policy_v1(
                        prisena_format_plugin_contract::WorkerCallPolicyV1 {
                            control_timeout_seconds: 5,
                            transfer_timeout_seconds: 10,
                        },
                    ),
                }),
                ..Default::default()
            }),
            transfer_id: Some("projection-7-1".into()),
            evidence_chunk: None,
        };
        let raw = fetch.encode_to_vec();
        let view = decode(&raw, NativeRetainedCodec::FetchResult).unwrap();
        view.validate_frame(&frame()).unwrap();
        let RequestView::Fetch { result, .. } = view else {
            panic!("fetch variant")
        };
        assert_eq!(result.job, "job");
        assert_eq!(result.result, "result");
        assert_eq!(result.policy.control_seconds, 5);
        assert_eq!(result.policy.transfer_seconds, 10);
        assert_eq!(result.sha, &[3; 32]);
        let mut unsupported = fetch;
        unsupported.evidence_chunk = Some(0);
        assert!(
            decode(
                &unsupported.encode_to_vec(),
                NativeRetainedCodec::FetchResult
            )
            .is_err()
        );
    }
}

#[cfg(test)]
mod native_bound_tests {
    use super::*;
    use prisena_format_plugin_contract::grpc_wire::*;
    use prost::Message;
    #[test]
    fn actual_generated_max_inline_projection_and_fetch_fit_native_envelope_without_shrinking_declaration()
     {
        let declared = 1024 * 1024;
        let id = "a".repeat(128);
        let context = CallContext {
            worker_epoch: Some(id.clone()),
            connection_epoch: u64::MAX,
        };
        let (private, wire) =
            native_request_bounds(NativeRetainedCodec::Projection, declared).unwrap();
        assert_eq!(
            private,
            prisena_format_plugin_contract::grpc::MAX_INLINE_PRIVATE_REQUEST_BYTES
        );
        let request = ProjectRetainedRequest {
            context: Some(context.clone()),
            session: Some(SessionReference {
                session_id: Some(id.clone()),
            }),
            operation_key: Some(id.clone()),
            inline_private_json: vec![b'x'; private],
            staged_input: None,
            transfer_id: Some(id.clone()),
        };
        assert_eq!(request.encoded_len(), wire);
        assert!(wire <= prisena_format_plugin_contract::grpc::CONTROL_ENCODED_MESSAGE_BYTES);
        assert!(decode(&request.encode_to_vec(), NativeRetainedCodec::Projection).is_ok());
        let mut over = request;
        over.inline_private_json.push(b'x');
        assert!(matches!(
            decode(&over.encode_to_vec(), NativeRetainedCodec::Projection),
            Err(Error::Capacity)
        ));
        let (_, fetch_wire) =
            native_request_bounds(NativeRetainedCodec::FetchResult, declared).unwrap();
        let fetch = FetchResultRequest {
            context: Some(context.clone()),
            result: Some(ResultReference {
                context: Some(context),
                job: Some(JobReference {
                    job_id: Some(id.clone()),
                }),
                result_id: Some(id.clone()),
                encoded_bytes: u64::MAX,
                object_sha256: vec![4; 32],
                published_session: Some(SessionReference {
                    session_id: Some(id.clone()),
                }),
                call_policy: Some(CallPolicySnapshot {
                    settings_revision: Some("settings-18446744073709551615".into()),
                    policy_schema_sha256: Some("0".repeat(64)),
                    values: prisena_format_plugin_contract::encode_worker_call_policy_v1(
                        prisena_format_plugin_contract::WorkerCallPolicyV1 {
                            control_timeout_seconds: 60,
                            transfer_timeout_seconds: 300,
                        },
                    ),
                }),
                ..Default::default()
            }),
            transfer_id: Some(id),
            evidence_chunk: None,
        };
        assert_eq!(fetch.encoded_len(), fetch_wire);
        assert!(fetch_wire <= prisena_format_plugin_contract::grpc::CONTROL_ENCODED_MESSAGE_BYTES);
    }
}
