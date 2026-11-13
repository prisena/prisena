//! Borrowed canonical native FetchResult chunk plan. Only actual source-owned
//! current F supplies its SAME future loan before owned field constructors.
use super::{WorkerConnectionError as E, retained_current::NativeRetainedCurrentLoan};
use prisena_format_plugin_contract::{
    grpc_wire::{CallContext, TransferChunk},
    native_protobuf_view::{Fields, require_singular},
};
use sha2::{Digest, Sha256};
use std::{alloc::Layout, mem::ManuallyDrop};
#[derive(Default)]
struct ChunkView<'a> {
    epoch: Option<&'a str>,
    connection_epoch: u64,
    has_context: bool,
    transfer: Option<&'a str>,
    ordinal: u32,
    offset: u64,
    total: u64,
    payload: &'a [u8],
    last: bool,
    sha: &'a [u8],
}
pub(super) struct Quote<'a> {
    view: ChunkView<'a>,
}
struct ValidationWork<'a> {
    view: ChunkView<'a>,
    fields: Fields<'a>,
    seen: u64,
}
pub(super) fn validation_working_layout() -> Layout {
    Layout::new::<ValidationWork<'static>>()
}
pub(super) fn preflight(raw: &[u8]) -> Result<Quote<'_>, E> {
    let fields = Fields::new_bulk_frame(raw).map_err(|_| E::ProtocolFailure)?;
    let mut work = ValidationWork {
        view: ChunkView::default(),
        fields,
        seen: 0,
    };
    while let Some(field) = work.fields.next_field().map_err(|_| E::ProtocolFailure)? {
        require_singular(&mut work.seen, field.number).map_err(|_| E::ProtocolFailure)?;
        match field.number {
            1 => {
                work.view.has_context = true;
                let mut context = Fields::new(field.bytes().map_err(|_| E::ProtocolFailure)?)
                    .map_err(|_| E::ProtocolFailure)?;
                let mut seen = 0;
                while let Some(field) = context.next_field().map_err(|_| E::ProtocolFailure)? {
                    require_singular(&mut seen, field.number).map_err(|_| E::ProtocolFailure)?;
                    match field.number {
                        1 => {
                            let text = field.text().map_err(|_| E::ProtocolFailure)?;
                            if !prisena_format_plugin_contract::grpc::valid_wire_id(text, 128) {
                                return Err(E::ProtocolFailure);
                            }
                            work.view.epoch = Some(text);
                        }
                        2 => {
                            work.view.connection_epoch =
                                field.varint().map_err(|_| E::ProtocolFailure)?
                        }
                        _ => return Err(E::ProtocolFailure),
                    }
                }
            }
            2 => {
                let text = field.text().map_err(|_| E::ProtocolFailure)?;
                if !prisena_format_plugin_contract::grpc::valid_wire_id(text, 128) {
                    return Err(E::ProtocolFailure);
                }
                work.view.transfer = Some(text);
            }
            3 => work.view.ordinal = field.uint32().map_err(|_| E::ProtocolFailure)?,
            4 => work.view.offset = field.varint().map_err(|_| E::ProtocolFailure)?,
            5 => work.view.total = field.varint().map_err(|_| E::ProtocolFailure)?,
            6 => {
                let bytes = field.bytes().map_err(|_| E::ProtocolFailure)?;
                if bytes.len() > prisena_format_plugin_contract::grpc::BULK_CHUNK_PAYLOAD_BYTES {
                    return Err(E::CapacityExceeded);
                }
                work.view.payload = bytes;
            }
            7 => work.view.last = field.boolean().map_err(|_| E::ProtocolFailure)?,
            8 => {
                let bytes = field.bytes().map_err(|_| E::ProtocolFailure)?;
                if bytes.len() > 32 {
                    return Err(E::ProtocolFailure);
                }
                work.view.sha = bytes;
            }
            _ => return Err(E::ProtocolFailure),
        }
    }
    Ok(Quote { view: work.view })
}
struct ProjectionValidationWork<'a> {
    fields: Fields<'a>,
    seen: u64,
    transfer: Option<&'a [u8]>,
}
pub(super) fn projection_validation_working_layout() -> Result<Layout, E> {
    Layout::new::<ProjectionValidationWork<'static>>()
        .extend(validation_working_layout())
        .map(|(layout, _)| layout.pad_to_align())
        .map_err(|_| E::CapacityExceeded)
}
/// Actual produced ProjectionChunk has only optional TransferChunk field2;
/// consume the borrowed outer, then use the SAME nested source quote. No
/// ProjectionChunk DTO, extra owned wrapper, field clone or generic Prost.
pub(super) fn preflight_projection(raw: &[u8]) -> Result<Quote<'_>, E> {
    let mut work = ProjectionValidationWork {
        fields: Fields::new_bulk_frame(raw).map_err(|_| E::ProtocolFailure)?,
        seen: 0,
        transfer: None,
    };
    while let Some(field) = work.fields.next_field().map_err(|_| E::ProtocolFailure)? {
        require_singular(&mut work.seen, field.number).map_err(|_| E::ProtocolFailure)?;
        if field.number != 2 {
            return Err(E::ProtocolFailure);
        }
        work.transfer = Some(field.bytes().map_err(|_| E::ProtocolFailure)?);
    }
    preflight(work.transfer.ok_or(E::ProtocolFailure)?)
}
impl Quote<'_> {
    pub(super) fn requested_layout<L: NativeRetainedCurrentLoan>(&self) -> Result<Layout, E> {
        let v = &self.view;
        source_requested_layout::<L>(
            v.epoch.map_or(0, str::len),
            v.transfer.map_or(0, str::len),
            v.payload.len(),
            v.sha.len(),
        )
    }
    pub(super) fn construct<L: NativeRetainedCurrentLoan>(self, loan: L) -> Owned<L> {
        fn string(s: &str) -> String {
            let mut value = String::with_capacity(s.len());
            value.push_str(s);
            value
        }
        fn bytes(s: &[u8]) -> Vec<u8> {
            let mut value = Vec::with_capacity(s.len());
            value.extend_from_slice(s);
            value
        }
        let v = self.view;
        Owned {
            chunk: Some(TransferChunk {
                context: v.has_context.then(|| CallContext {
                    worker_epoch: v.epoch.map(string),
                    connection_epoch: v.connection_epoch,
                }),
                transfer_id: v.transfer.map(string),
                ordinal: v.ordinal,
                offset: v.offset,
                encoded_total: v.total,
                payload: bytes(v.payload),
                final_chunk: v.last,
                object_sha256: bytes(v.sha),
            }),
            loan: ManuallyDrop::new(Some(loan)),
        }
    }
}
pub(super) struct Owned<L: NativeRetainedCurrentLoan> {
    chunk: Option<TransferChunk>,
    loan: ManuallyDrop<Option<L>>,
}
impl<L: NativeRetainedCurrentLoan> Owned<L> {
    pub(super) fn chunk(&self) -> &TransferChunk {
        self.chunk.as_ref().expect("actual owned transfer chunk")
    }
}
impl<L: NativeRetainedCurrentLoan> Drop for Owned<L> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(loan) = self.loan.as_ref() {
                loan.poison_original();
            }
            std::mem::forget(self.chunk.take());
            return;
        }
        drop(self.chunk.take());
        drop(unsafe { ManuallyDrop::take(&mut self.loan) });
        self.loan = ManuallyDrop::new(None);
    }
}

/// Fixed actual native Transfer producer validation. Ordinary TransferValidator
/// keeps its public owning result API; this source emits no String/Vec copies.
pub(super) struct NativeTransferValidator {
    transfer: [u8; 96],
    transfer_len: usize,
    ordinal: u32,
    received: u64,
    total: Option<u64>,
    sha: [u8; 32],
    digest: Sha256,
    complete: bool,
}
impl NativeTransferValidator {
    pub(super) fn new() -> Self {
        Self {
            transfer: [0; 96],
            transfer_len: 0,
            ordinal: 0,
            received: 0,
            total: None,
            sha: [0; 32],
            digest: Sha256::new(),
            complete: false,
        }
    }
    pub(super) fn requested_working_layout() -> Layout {
        Layout::new::<Self>()
    }
    pub(super) fn observe(
        &mut self,
        chunk: &TransferChunk,
        context: &CallContext,
    ) -> Result<(), E> {
        use prisena_format_plugin_contract::grpc::{
            BULK_CHUNK_PAYLOAD_BYTES, MAX_TRANSFER_CHUNKS, MAX_TRANSFER_OBJECT_BYTES, valid_wire_id,
        };
        if self.complete
            || chunk.context.as_ref() != Some(context)
            || chunk.ordinal != self.ordinal
            || chunk.payload.len() > BULK_CHUNK_PAYLOAD_BYTES
            || self.ordinal >= MAX_TRANSFER_CHUNKS
            || chunk.encoded_total > MAX_TRANSFER_OBJECT_BYTES
            || (chunk.payload.is_empty() && !chunk.final_chunk)
        {
            return Err(E::ProtocolFailure);
        }
        let transfer = chunk
            .transfer_id
            .as_deref()
            .filter(|v| valid_wire_id(v, self.transfer.len()))
            .ok_or(E::ProtocolFailure)?;
        let first = self.total.is_none();
        if (!first
            && (&self.transfer[..self.transfer_len] != transfer.as_bytes()
                || self.sha.as_slice() != chunk.object_sha256.as_slice()))
            || self.total.is_some_and(|v| v != chunk.encoded_total)
            || chunk.object_sha256.len() != self.sha.len()
            || chunk.offset != self.received
        {
            return Err(E::ProtocolFailure);
        }
        let received = self
            .received
            .checked_add(chunk.payload.len() as u64)
            .ok_or(E::CapacityExceeded)?;
        if received > chunk.encoded_total || chunk.final_chunk != (received == chunk.encoded_total)
        {
            return Err(E::ProtocolFailure);
        }
        if first {
            self.transfer[..transfer.len()].copy_from_slice(transfer.as_bytes());
            self.transfer_len = transfer.len();
            self.sha.copy_from_slice(&chunk.object_sha256);
            self.total = Some(chunk.encoded_total);
        }
        self.digest.update(&chunk.payload);
        self.received = received;
        self.ordinal += 1;
        if chunk.final_chunk {
            let actual: [u8; 32] = self.digest.clone().finalize().into();
            if actual != self.sha {
                return Err(E::ProtocolFailure);
            }
            self.complete = true;
        }
        Ok(())
    }
    pub(super) fn finish(self) -> Result<(), E> {
        if self.complete {
            Ok(())
        } else {
            Err(E::ProtocolFailure)
        }
    }
}

fn source_requested_layout<L: NativeRetainedCurrentLoan>(
    epoch: usize,
    transfer: usize,
    payload: usize,
    sha: usize,
) -> Result<Layout, E> {
    let bytes = Layout::new::<Owned<L>>()
        .size()
        .checked_add(Layout::new::<TransferChunk>().size())
        .and_then(|n| n.checked_add(epoch))
        .and_then(|n| n.checked_add(transfer))
        .and_then(|n| n.checked_add(payload))
        .and_then(|n| n.checked_add(sha))
        .and_then(|n| n.checked_add(Layout::new::<Quote<'static>>().size()))
        .and_then(|n| n.checked_add(Layout::new::<ChunkView<'static>>().size()))
        .and_then(|n| n.checked_add(Layout::new::<CallContext>().size()))
        .and_then(|n| n.checked_add(Layout::new::<String>().size()))
        .and_then(|n| n.checked_add(Layout::new::<Vec<u8>>().size()))
        .ok_or(E::CapacityExceeded)?;
    Layout::from_size_align(
        bytes,
        Layout::new::<Owned<L>>()
            .align()
            .max(Layout::new::<TransferChunk>().align()),
    )
    .map_err(|_| E::CapacityExceeded)
}
/// Actual selected native constructor family upper bound. Exact decoded quotes
/// still price their real field lengths before construction; this quantity
/// alone gives no canonical producer/profile/source/payment authority.
pub(super) fn maximum_source_requested_layout<L: NativeRetainedCurrentLoan>() -> Result<Layout, E> {
    source_requested_layout::<L>(
        128,
        128,
        prisena_format_plugin_contract::grpc::BULK_CHUNK_PAYLOAD_BYTES,
        32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;
    struct Loan;
    impl NativeRetainedCurrentLoan for Loan {
        fn poison_original(&self) {}
    }
    #[test]
    fn immutable_transfer_quote_roundtrips_allactualfields_andrejects_unknown_or_duplicate_before_owned_ctor()
     {
        let chunk = TransferChunk {
            context: Some(CallContext {
                worker_epoch: Some("worker".into()),
                connection_epoch: 9,
            }),
            transfer_id: Some("transfer".into()),
            ordinal: 3,
            offset: 7,
            encoded_total: 12,
            payload: b"payload".to_vec(),
            final_chunk: true,
            object_sha256: vec![4; 32],
        };
        let wire = chunk.encode_to_vec();
        let quote = preflight(&wire).unwrap();
        assert!(
            quote.requested_layout::<Loan>().unwrap().size()
                >= chunk.payload.len() + chunk.object_sha256.len()
        );
        let owned = quote.construct(Loan);
        assert_eq!(owned.chunk(), &chunk);
        let mut duplicate = wire.clone();
        duplicate.extend_from_slice(&[0x18, 3]);
        assert!(preflight(&duplicate).is_err());
        let mut unknown = wire;
        unknown.extend_from_slice(&[0x48, 1]);
        assert!(preflight(&unknown).is_err());
    }
    #[test]
    fn actual_projection_outer_field2_borrows_transfer_and_refuses_reserved_duplicate_or_missing_before_owned()
     {
        let transfer = TransferChunk {
            context: Some(CallContext {
                worker_epoch: Some("actual-epoch".into()),
                connection_epoch: 1,
            }),
            transfer_id: Some("projection-1".into()),
            payload: b"payload".to_vec(),
            object_sha256: vec![3; 32],
            final_chunk: true,
            ..TransferChunk::default()
        };
        let wire = prisena_format_plugin_contract::grpc_wire::ProjectionChunk {
            transfer: Some(transfer.clone()),
        }
        .encode_to_vec();
        let owned = preflight_projection(&wire).unwrap().construct(Loan);
        assert_eq!(owned.chunk(), &transfer);
        let mut duplicate = wire.clone();
        duplicate.extend_from_slice(&wire);
        assert!(preflight_projection(&duplicate).is_err());
        assert!(
            preflight_projection(&[0x0a, 0]).is_err(),
            "reserved oldfield1 never produced by supported source"
        );
        assert!(preflight_projection(&[]).is_err());
    }
    #[test]
    fn actual_full_bulk_payload_preflights_both_source_envelopes_while_control_scanner_remains64k()
    {
        let transfer = TransferChunk {
            context: Some(CallContext {
                worker_epoch: Some("actual-epoch".into()),
                connection_epoch: 1,
            }),
            transfer_id: Some("bulk-transfer".into()),
            payload: vec![7; prisena_format_plugin_contract::grpc::BULK_CHUNK_PAYLOAD_BYTES],
            object_sha256: vec![9; 32],
            final_chunk: true,
            ..TransferChunk::default()
        };
        let bare = transfer.encode_to_vec();
        let outer = prisena_format_plugin_contract::grpc_wire::ProjectionChunk {
            transfer: Some(transfer),
        }
        .encode_to_vec();
        for wire in [&bare, &outer] {
            assert!(
                wire.len() > prisena_format_plugin_contract::grpc::CONTROL_ENCODED_MESSAGE_BYTES
            );
            assert!(wire.len() <= prisena_format_plugin_contract::grpc::BULK_ENCODED_MESSAGE_BYTES);
            assert!(
                matches!(
                    Fields::new(wire),
                    Err(prisena_format_plugin_contract::native_protobuf_view::Error::Bound)
                ),
                "controlgrammar cannotbe widened bybulk support"
            );
        }
        assert!(preflight(&bare).is_ok());
        assert!(preflight_projection(&outer).is_ok());
        let oversized =
            vec![0; prisena_format_plugin_contract::grpc::BULK_ENCODED_MESSAGE_BYTES + 1];
        assert!(Fields::new_bulk_frame(&oversized).is_err());
        assert!(preflight(&oversized).is_err());
        assert!(preflight_projection(&oversized).is_err());
    }
}
