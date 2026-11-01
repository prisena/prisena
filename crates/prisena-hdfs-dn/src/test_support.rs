//! T-N5 memory-only peer with fictitious identities, keys and data. Explicit
//! opt-in test feature; no socket, task, KDC, DNS, file or external host is used.
//! Peer storage is test scaffolding, not a native application funding adapter.
//! Every corruption below changes one message from this test double and checks
//! the client's own defensive state machine; no network interception is involved.

use crate::checksum::Checksum;
use crate::proto::{self, Builder, Fields};
use crate::transport::Io;
use crate::*;
use krb5::checked::{CheckedServiceCredential, ServiceCredentialParts};
use krb5::token::{ContextKey, PerMessageTokens, Role};
use prisena_hdfs_nn::sasl;
use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};

pub const NOW: i64 = 1_700_000_000;
pub const END: i64 = NOW + 3600;
pub const MICROSECONDS: u32 = 123_456;
const SERVER_SEQUENCE: u64 = 41;
pub const SESSION_KEY: [u8; 32] = [0x45; 32];
pub const ACCEPTOR_KEY: [u8; 32] = [0x53; 32];
pub const TICKET_CIPHER: [u8; 40] = [0x6b; 40];
pub const TOKEN_PASSWORD: [u8; 32] = [0x71; 32];
pub const TOKEN_IDENTIFIER: &[u8] = b"fictitious-read-token-for-block-42";
pub const POOL: &str = "fictitious-block-pool";
pub const BLOCK_ID: u64 = 42;

/// Finite defensive cases, with no supplied protocol bytes or real authority.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Case {
    #[default]
    Normal,
    NoAcceptorSubkey,
    ApRepChanged,
    ApRepNoSequence,
    ApRepWrongEnctype,
    ApRepShortKey,
    ApRepLongKey,
    ApRepTooLong,
    OfferChanged,
    OfferWithoutPrivacy,
    OfferSealed,
    OfferTooLong,
    OfferMaximumTooSmall,
    OfferWrongSubkeyFlag,
    SuccessWithPayload,
    SuccessWrongStatus,
    SuccessExtraField,
    RecordUnsealed,
    RecordChanged,
    RecordReplay,
    RecordJump,
    RecordReordered,
    RecordReflected,
    RecordWrongSubkeyFlag,
    RecordTooLong,
    RecordEmpty,
    HeaderTooLong,
    BodyTooLong,
    ChecksumChanged,
    PacketSequenceJump,
    PacketOffsetChanged,
    PacketNegativeLength,
    PacketDuplicateField,
    PacketPartialChunk,
    PacketPastRange,
    PacketEarlyLast,
    PacketLastWithData,
    PacketUnaligned,
    PacketSyncBlock,
    PacketWrongWireType,
    MissingLastPacket,
    ShortData,
    TrailingPlaintext,
    TrailingWire,
    AccessToken,
    AccessTokenInvalidText,
    AccessTokenLongText,
    ResponseRemote(u64),
    ResponseExtraField(u32),
    ResponseSuccessText(u32),
    UnsupportedChecksum,
    StrideTooSmall,
    StrideTooLarge,
    ChecksumOffsetChanged,
    StopBeforeReply,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Counts {
    pub attempts: usize,
    pub live_streams: usize,
    pub read_requests: usize,
    pub rejected_block_requests: usize,
    pub acknowledgements: usize,
    pub write_eof: usize,
    pub eof: usize,
    pub sent: usize,
    pub received: usize,
    pub would_block: usize,
    pub interrupted: usize,
}
#[derive(Default)]
struct Captured {
    sent: Vec<u8>,
    initiator_subkey: Vec<u8>,
}
#[derive(Clone, Default)]
pub struct Observer(Arc<Mutex<Counts>>, Arc<Mutex<Captured>>);
impl Observer {
    pub fn counts(&self) -> Counts {
        *self.0.lock().unwrap()
    }
    /// Fictitious client bytes only, never production credentials or traffic.
    pub fn sent_bytes(&self) -> Vec<u8> {
        self.1.lock().unwrap().sent.clone()
    }
    pub fn initiator_subkey(&self) -> Vec<u8> {
        self.1.lock().unwrap().initiator_subkey.clone()
    }
}
/// Configures a finite memory-only test peer. `record_bytes` fragments the
/// protected stream across protocol boundaries; `io_bytes` forces partial IO.
pub struct Peer {
    pub case: Case,
    pub checksum_crc32c: bool,
    pub stride: usize,
    pub block_length: usize,
    pub record_bytes: usize,
    pub io_bytes: usize,
    /// Emit one WouldBlock and one Interrupted on each direction's first calls.
    pub transient_io: bool,
    pub observer: Observer,
}
impl Default for Peer {
    fn default() -> Self {
        Self {
            case: Case::Normal,
            checksum_crc32c: true,
            stride: 512,
            block_length: 1537,
            record_bytes: 701,
            io_bytes: 19,
            transient_io: false,
            observer: Observer::default(),
        }
    }
}
impl Peer {
    /// Runs precisely the production SASL, request, packet, CRC, ACK and EOF
    /// machinery with a memory-only transport; binding validation is unchanged.
    pub async fn read<C: Control, F: Funding>(
        self,
        binding: DataNodeBinding<'_>,
        segment: Segment<'_>,
        credential: &CheckedServiceCredential,
        control: &C,
        funding: &F,
        limits: Limits,
    ) -> Result<SegmentData<F::Permit>> {
        crate::transport::read_test_peer(
            binding,
            segment,
            credential,
            control,
            funding,
            limits,
            || self.into_io(),
        )
        .await
    }
    pub(crate) fn into_io(self) -> MemoryIo {
        assert!((1..=sasl::MAX_PLAINTEXT_BYTES).contains(&self.record_bytes));
        assert!(self.io_bytes > 0);
        {
            let mut counts = self.observer.0.lock().unwrap();
            counts.attempts += 1;
            counts.live_streams += 1;
        }
        MemoryIo {
            peer: self,
            stage: 0,
            input: Vec::new(),
            output: VecDeque::new(),
            tokens: None,
            client_sequence: None,
            server_sequence: SERVER_SEQUENCE + 1,
            application: Vec::new(),
            stopped: false,
            read_calls: 0,
            write_calls: 0,
        }
    }
}
pub fn segment(block_length: usize, offset: u64, length: u64) -> Segment<'static> {
    Segment {
        block: Block {
            pool: POOL,
            id: BLOCK_ID,
            generation: 7,
            length: block_length as u64,
        },
        token: BlockToken {
            identifier: TOKEN_IDENTIFIER,
            password: &TOKEN_PASSWORD,
            kind: "HDFS_BLOCK_TOKEN",
            service: "",
        },
        offset,
        length,
    }
}
pub fn oracle(offset: usize, length: usize) -> Vec<u8> {
    (offset..offset + length)
        .map(|n| (n.wrapping_mul(37).wrapping_add(11) % 251) as u8)
        .collect()
}

pub(crate) struct MemoryIo {
    peer: Peer,
    stage: u8,
    input: Vec<u8>,
    output: VecDeque<u8>,
    tokens: Option<PerMessageTokens<ContextKey>>,
    client_sequence: Option<u64>,
    server_sequence: u64,
    application: Vec<u8>,
    stopped: bool,
    read_calls: usize,
    write_calls: usize,
}
impl Drop for MemoryIo {
    fn drop(&mut self) {
        self.peer.observer.0.lock().unwrap().live_streams -= 1;
    }
}
impl Io for MemoryIo {
    async fn ready(&self, write: bool) -> io::Result<()> {
        if self.stopped && !write {
            std::future::pending::<()>().await;
        }
        Ok(())
    }
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.read_calls += 1;
        self.transient(self.read_calls)?;
        let count = bytes.len().min(self.output.len()).min(self.peer.io_bytes);
        for byte in &mut bytes[..count] {
            *byte = self.output.pop_front().unwrap();
        }
        let mut counts = self.peer.observer.0.lock().unwrap();
        counts.received += count;
        if count == 0 {
            counts.eof += 1;
        }
        Ok(count)
    }
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.write_calls += 1;
        self.transient(self.write_calls)?;
        let count = bytes.len().min(self.peer.io_bytes);
        let mut capture = self.peer.observer.1.lock().unwrap();
        // Finite test-scaffolding capture, independent of native policy quotes.
        assert!(capture.sent.len() + count <= 16 * 1024 * 1024);
        capture.sent.extend_from_slice(&bytes[..count]);
        drop(capture);
        self.input.extend_from_slice(&bytes[..count]);
        self.peer.observer.0.lock().unwrap().sent += count;
        self.process()
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
        Ok(count)
    }
    async fn shutdown_write(&mut self) -> io::Result<()> {
        self.peer.observer.0.lock().unwrap().write_eof += 1;
        Ok(())
    }
}
impl MemoryIo {
    fn transient(&self, call: usize) -> io::Result<()> {
        if self.peer.transient_io && call <= 2 {
            let mut counts = self.peer.observer.0.lock().unwrap();
            return Err(io::Error::from(if call == 1 {
                counts.would_block += 1;
                io::ErrorKind::WouldBlock
            } else {
                counts.interrupted += 1;
                io::ErrorKind::Interrupted
            }));
        }
        Ok(())
    }
    fn process(&mut self) -> Result<()> {
        loop {
            if self.stage == 0 {
                if self.input.len() < 4 {
                    return Ok(());
                }
                assert_eq!(&self.input[..4], &0xdead_beefu32.to_be_bytes());
                self.input.drain(..4);
                self.stage = 1;
            }
            let message = if self.stage <= 3 {
                let Some((length, prefix)) = complete_length(&self.input)? else {
                    return Ok(());
                };
                if self.input.len() < prefix + length {
                    return Ok(());
                }
                let bytes = self.input[prefix..prefix + length].to_vec();
                self.input.drain(..prefix + length);
                bytes
            } else {
                if self.input.len() < 4 {
                    return Ok(());
                }
                let len = u32::from_be_bytes(self.input[..4].try_into().unwrap()) as usize;
                if self.input.len() < 4 + len {
                    return Ok(());
                }
                let token = self.input[4..4 + len].to_vec();
                self.input.drain(..4 + len);
                let verified = self.tokens.as_ref().unwrap().unwrap(&token).unwrap();
                assert_eq!(verified.seq, self.client_sequence.unwrap());
                assert_eq!(
                    verified.flags,
                    if self.peer.case == Case::NoAcceptorSubkey {
                        2
                    } else {
                        6
                    }
                );
                self.client_sequence = Some(verified.seq + 1);
                self.application.extend(verified.message);
                if self.stage == 4 {
                    if self.application.len() < 3 {
                        continue;
                    }
                    assert_eq!(&self.application[..3], &[0, 28, 81]);
                    let Some((len, prefix)) = complete_length(&self.application[3..])? else {
                        continue;
                    };
                    if self.application.len() < 3 + prefix + len {
                        continue;
                    }
                    let request = self.application[3 + prefix..].to_vec();
                    self.application.clear();
                    self.reply_to_read(&request)?;
                    self.stage = 5;
                    continue;
                }
                let Some((len, prefix)) = complete_length(&self.application)? else {
                    continue;
                };
                if self.application.len() < prefix + len {
                    continue;
                }
                assert_eq!(
                    Fields::parse(&self.application[prefix..], &[1])?.need_uint(1)?,
                    6
                );
                self.peer.observer.0.lock().unwrap().acknowledgements += 1;
                self.application.clear();
                self.stage = 6;
                continue;
            };
            let fields = Fields::parse(&message, &[1, 2])?;
            assert_eq!(fields.need_uint(1)?, 0);
            let payload = fields.need_bytes(2)?;
            match self.stage {
                1 => {
                    let initiator = initiator_subkey(payload);
                    self.peer.observer.1.lock().unwrap().initiator_subkey = initiator.clone();
                    let (subkey, acceptor) = if self.peer.case == Case::NoAcceptorSubkey {
                        (initiator, false)
                    } else {
                        (ACCEPTOR_KEY.to_vec(), true)
                    };
                    self.tokens = Some(PerMessageTokens::new(
                        ContextKey::new(20, &subkey).unwrap(),
                        Role::Acceptor,
                        acceptor,
                    ));
                    let reply = ap_rep(self.peer.case);
                    self.control(&reply)?;
                }
                2 => {
                    assert!(payload.is_empty());
                    let maximum = if self.peer.case == Case::OfferMaximumTooSmall {
                        sasl::SEALED_OVERHEAD_BYTES as u32
                    } else {
                        65_536u32
                    };
                    let max = maximum.to_be_bytes();
                    let offer = [
                        if self.peer.case == Case::OfferWithoutPrivacy {
                            2
                        } else {
                            4
                        },
                        max[1],
                        max[2],
                        max[3],
                    ];
                    // Correct key, deliberately inconsistent subkey bit. This
                    // token must pass MAC verification before the flag check.
                    let inconsistent = PerMessageTokens::new(
                        ContextKey::new(20, &ACCEPTOR_KEY).unwrap(),
                        Role::Acceptor,
                        false,
                    );
                    let tokens = if self.peer.case == Case::OfferWrongSubkeyFlag {
                        &inconsistent
                    } else {
                        self.tokens.as_ref().unwrap()
                    };
                    let mut token = if self.peer.case == Case::OfferSealed {
                        tokens
                            .emit_wrap_full(SERVER_SEQUENCE, &offer, 0, 0, Some(&[0x29; 16]))
                            .unwrap()
                    } else {
                        tokens
                            .emit_wrap_unsealed(SERVER_SEQUENCE, &offer, 0)
                            .unwrap()
                    };
                    match self.peer.case {
                        Case::OfferChanged => *token.last_mut().unwrap() ^= 1,
                        Case::OfferTooLong => token.push(0),
                        _ => {}
                    }
                    if self.peer.case == Case::OfferWrongSubkeyFlag {
                        let verified = PerMessageTokens::new(
                            ContextKey::new(20, &ACCEPTOR_KEY).unwrap(),
                            Role::Initiator,
                            true,
                        )
                        .verify_wrap_unsealed(&token)
                        .unwrap();
                        assert_eq!(verified.flags, 1); // authenticated, no subkey bit
                    }
                    self.control(&token)?;
                }
                3 => {
                    let selection = self
                        .tokens
                        .as_ref()
                        .unwrap()
                        .verify_wrap_unsealed(payload)
                        .unwrap();
                    assert_eq!(selection.message[0], 4);
                    self.client_sequence = Some(selection.seq + 1);
                    if self.peer.case == Case::SuccessExtraField {
                        let mut message = Builder::new();
                        message.uint(1, 0)?;
                        message.bytes(2, &[])?;
                        message.uint(6, 1)?;
                        self.output.extend(proto::delimited(&message.finish())?);
                    } else {
                        let mut message = Builder::new();
                        message.uint(1, u64::from(self.peer.case == Case::SuccessWrongStatus))?;
                        message.bytes(
                            2,
                            if self.peer.case == Case::SuccessWithPayload {
                                &[1]
                            } else {
                                &[]
                            },
                        )?;
                        self.output.extend(proto::delimited(&message.finish())?);
                    }
                }
                _ => unreachable!(),
            }
            self.stage += 1;
        }
    }
    fn control(&mut self, payload: &[u8]) -> Result<()> {
        let mut message = Builder::new();
        message.uint(1, 0)?;
        message.bytes(2, payload)?;
        self.output.extend(proto::delimited(&message.finish())?);
        Ok(())
    }
    fn record(&mut self, plain: &[u8]) {
        let seq = self.server_sequence;
        self.server_sequence += 1;
        let tokens = self.tokens.as_ref().unwrap();
        let token = tokens
            .emit_wrap_full(seq, plain, 0, 0, Some(&[0x29; 16]))
            .unwrap();
        self.output.extend((token.len() as u32).to_be_bytes());
        self.output.extend(token);
    }
    fn reply_to_read(&mut self, raw: &[u8]) -> Result<()> {
        let request = Fields::parse(raw, &[1, 2, 3, 4])?;
        assert_eq!(request.need_uint(4)?, 1);
        let client = Fields::parse(request.need_bytes(1)?, &[1, 2])?;
        let base = Fields::parse(client.need_bytes(1)?, &[1, 2])?;
        let block = Fields::parse(base.need_bytes(1)?, &[1, 2, 3, 4])?;
        let token = Fields::parse(base.need_bytes(2)?, &[1, 2, 3, 4])?;
        assert_eq!(block.need_bytes(1)?, POOL.as_bytes());
        assert_eq!(block.need_uint(3)?, 7);
        assert_eq!(block.need_uint(4)?, self.peer.block_length as u64);
        assert_eq!(token.need_bytes(1)?, TOKEN_IDENTIFIER);
        assert_eq!(token.need_bytes(2)?, TOKEN_PASSWORD);
        let wrong_block = block.need_uint(2)? != BLOCK_ID;
        {
            let mut counts = self.peer.observer.0.lock().unwrap();
            counts.read_requests += 1;
            counts.rejected_block_requests += usize::from(wrong_block);
        }
        if self.peer.case == Case::StopBeforeReply {
            self.stopped = true;
            return Ok(());
        }
        if wrong_block
            || matches!(
                self.peer.case,
                Case::AccessToken | Case::AccessTokenInvalidText | Case::AccessTokenLongText
            )
        {
            let mut response = Builder::new();
            response.uint(1, 5)?;
            let text = match self.peer.case {
                Case::AccessTokenInvalidText => vec![0xff],
                Case::AccessTokenLongText => vec![b'x'; 4097],
                _ => b"fictitious private peer text".to_vec(),
            };
            response.bytes(5, &text)?;
            self.record(&proto::delimited(&response.finish())?);
            return Ok(());
        }
        if let Case::ResponseRemote(status) = self.peer.case {
            let mut response = Builder::new();
            response.uint(1, status)?;
            response.bytes(5, &[0xff])?;
            self.record(&proto::delimited(&response.finish())?);
            return Ok(());
        }
        let offset = request.need_uint(2)? as usize;
        let length = request.need_uint(3)? as usize;
        let stride = self.peer.stride;
        let start = offset / stride * stride;
        let end = (offset + length).div_ceil(stride) * stride;
        let end = end.min(self.peer.block_length);
        let mut checksum = Builder::new();
        checksum.uint(
            1,
            if self.peer.case == Case::UnsupportedChecksum {
                0
            } else if self.peer.checksum_crc32c {
                2
            } else {
                1
            },
        )?;
        checksum.uint(
            2,
            match self.peer.case {
                Case::StrideTooSmall => 511,
                Case::StrideTooLarge => 65_537,
                _ => stride as u64,
            },
        )?;
        let mut info = Builder::new();
        info.bytes(1, &checksum.finish())?;
        info.uint(
            2,
            (start + usize::from(self.peer.case == Case::ChecksumOffsetChanged)) as u64,
        )?;
        let mut response = Builder::new();
        response.uint(1, 0)?;
        response.bytes(4, &info.finish())?;
        match self.peer.case {
            Case::ResponseExtraField(6) => response.uint(6, 1)?,
            Case::ResponseExtraField(tag) | Case::ResponseSuccessText(tag) => {
                response.bytes(tag, b"fictitious private peer text")?
            }
            _ => {}
        }
        let mut bytes = proto::delimited(&response.finish())?;
        let mut pos = start;
        let mut seq = 0;
        // Fit every generated body under 256KiB, with full checksum chunks.
        let packet_bytes = (MAX_PACKET_BODY_BYTES / (stride + 4)).max(1) * stride;
        while pos < end {
            if seq == 0 && self.peer.case == Case::PacketEarlyLast {
                bytes.extend(self.packet(pos, seq, true, 0));
                break;
            }
            let len = if seq == 0 && self.peer.case == Case::PacketPartialChunk {
                700
            } else {
                (end - pos).min(packet_bytes)
            };
            let last = self.peer.case == Case::PacketLastWithData;
            bytes.extend(self.packet(pos, seq, last, len));
            pos += len;
            seq += 1;
        }
        if self.peer.case == Case::PacketPastRange {
            bytes.extend(self.packet(end, seq, false, stride));
            seq += 1;
            pos = end + stride;
        }
        if self.peer.case == Case::PacketUnaligned {
            bytes.extend(self.packet(end, seq, false, 1));
            seq += 1;
            pos = end + 1;
        }
        if self.peer.case != Case::MissingLastPacket {
            bytes.extend(self.packet(pos, seq, true, 0));
        }
        if self.peer.case == Case::TrailingPlaintext {
            bytes.push(7);
        }
        let record_bytes = self.peer.record_bytes;
        let mut records = Vec::new();
        for plain in bytes.chunks(record_bytes) {
            let inconsistent = PerMessageTokens::new(
                ContextKey::new(20, &ACCEPTOR_KEY).unwrap(),
                Role::Acceptor,
                false,
            );
            let tokens = if self.peer.case == Case::RecordWrongSubkeyFlag {
                &inconsistent
            } else {
                self.tokens.as_ref().unwrap()
            };
            let sequence = if self.peer.case == Case::RecordJump {
                self.server_sequence + 1
            } else {
                self.server_sequence
            };
            let mut token = if self.peer.case == Case::RecordUnsealed {
                tokens.emit_wrap_unsealed(sequence, plain, 0).unwrap()
            } else {
                tokens
                    .emit_wrap_full(sequence, plain, 0, 0, Some(&[0x29; 16]))
                    .unwrap()
            };
            match self.peer.case {
                Case::RecordChanged => *token.last_mut().unwrap() ^= 1,
                Case::RecordReflected => token[2] &= !1,
                Case::RecordTooLong => token.resize(
                    sasl::MAX_PLAINTEXT_BYTES + sasl::SEALED_OVERHEAD_BYTES + 1,
                    0,
                ),
                Case::RecordEmpty => {
                    token = tokens
                        .emit_wrap_full(sequence, &[], 0, 0, Some(&[0x29; 16]))
                        .unwrap()
                }
                _ => {}
            }
            if self.peer.case == Case::RecordWrongSubkeyFlag {
                let verified = PerMessageTokens::new(
                    ContextKey::new(20, &ACCEPTOR_KEY).unwrap(),
                    Role::Initiator,
                    true,
                )
                .unwrap(&token)
                .unwrap();
                assert_eq!(verified.flags, 3); // authenticated sealed token
            }
            let mut record = (token.len() as u32).to_be_bytes().to_vec();
            record.extend(token);
            records.push(record);
            self.server_sequence += 1;
        }
        if self.peer.case == Case::RecordReplay && records.len() > 1 {
            records[1] = records[0].clone();
        }
        if self.peer.case == Case::RecordReordered && records.len() > 1 {
            records.swap(0, 1);
        }
        if self.peer.case == Case::ShortData {
            records.pop();
        }
        for record in records {
            self.output.extend(record);
        }
        if self.peer.case == Case::TrailingWire {
            self.output.push_back(1);
        }
        Ok(())
    }
    fn packet(&self, offset: usize, sequence: u64, last: bool, length: usize) -> Vec<u8> {
        let case = self.peer.case;
        let first = sequence == 0;
        let mut header = Builder::new();
        header.fixed64(
            1,
            (offset + usize::from(first && case == Case::PacketOffsetChanged)) as u64,
        );
        header.fixed64(
            2,
            sequence + u64::from(first && case == Case::PacketSequenceJump),
        );
        header.uint(3, u64::from(last)).unwrap();
        let data_len = if first && case == Case::PacketNegativeLength {
            u32::MAX
        } else {
            length as u32
        };
        if first && case == Case::PacketWrongWireType {
            header.uint(4, data_len as u64).unwrap();
        } else {
            header.fixed32(4, data_len);
        }
        if first && case == Case::PacketSyncBlock {
            header.uint(5, 1).unwrap();
        }
        if first && case == Case::PacketDuplicateField {
            header.fixed64(2, sequence);
        }
        let mut header = header.finish();
        if first && case == Case::HeaderTooLong {
            header.resize(MAX_PACKET_HEADER_BYTES + 1, 0);
        }
        let mut checksums = Vec::new();
        let data = oracle(offset, length);
        let crc = if self.peer.checksum_crc32c {
            Checksum::Crc32c
        } else {
            Checksum::Crc32
        };
        for chunk in data.chunks(self.peer.stride) {
            checksums.extend(crc.compute(chunk).to_be_bytes());
        }
        if first && case == Case::ChecksumChanged {
            checksums[0] ^= 1;
        }
        let body_len = if first && case == Case::BodyTooLong {
            MAX_PACKET_BODY_BYTES + 1
        } else {
            checksums.len() + data.len()
        };
        let mut packet = ((body_len + 4) as u32).to_be_bytes().to_vec();
        packet.extend((header.len() as u16).to_be_bytes());
        packet.extend(header);
        packet.extend(checksums);
        packet.extend(data);
        packet
    }
}
fn complete_length(bytes: &[u8]) -> Result<Option<(usize, usize)>> {
    for (i, byte) in bytes.iter().take(3).enumerate() {
        if byte & 128 == 0 {
            let mut pos = 0;
            let len = proto::take_varint(&bytes[..=i], &mut pos)?;
            return Ok(Some((len as usize, pos)));
        }
    }
    Ok(None)
}

// Small DER constructors/readers for this finite fictitious peer, not an input
// decoder or production authority. The AP-REP echoes the explicit fixed time.
fn tlv(tag: u8, bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    if bytes.len() < 128 {
        out.push(bytes.len() as u8);
    } else {
        let length = bytes.len().to_be_bytes();
        let first = length.iter().position(|b| *b != 0).unwrap();
        out.push(0x80 | (length.len() - first) as u8);
        out.extend(&length[first..]);
    }
    out.extend(bytes);
    out
}
fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    tlv(0x30, &parts.concat())
}
fn field(index: u8, bytes: Vec<u8>) -> Vec<u8> {
    tlv(0xa0 | index, &bytes)
}
fn int(value: u32) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    let first = bytes.iter().position(|b| *b != 0).unwrap_or(3);
    let mut body = bytes[first..].to_vec();
    if body[0] & 128 != 0 {
        body.insert(0, 0);
    }
    tlv(2, &body)
}
fn name(principal: &krb5::Principal) -> Vec<u8> {
    seq(&[
        field(0, int(principal.name_type as u32)),
        field(
            1,
            seq(&principal
                .components
                .iter()
                .map(|s| tlv(0x1b, s.as_bytes()))
                .collect::<Vec<_>>()),
        ),
    ])
}
fn encrypted(enctype: u32, bytes: &[u8]) -> Vec<u8> {
    seq(&[field(0, int(enctype)), field(2, tlv(4, bytes))])
}
pub fn credential() -> CheckedServiceCredential {
    let client = krb5::Principal::new(1, ["reader"], "PRISENA.TEST");
    let service = krb5::Principal::new(2, ["dn", "fixture.test"], "PRISENA.TEST");
    let ticket = tlv(
        0x61,
        &seq(&[
            field(0, int(5)),
            field(1, tlv(0x1b, service.realm.as_bytes())),
            field(2, name(&service)),
            field(3, encrypted(20, &TICKET_CIPHER)),
        ]),
    );
    CheckedServiceCredential::import(
        ServiceCredentialParts {
            client: &client,
            service: &service,
            ticket: &ticket,
            ticket_enctype: 20,
            session_key_enctype: 20,
            session_key: &SESSION_KEY,
            flags: 0,
            authtime: NOW - 60,
            starttime: Some(NOW),
            endtime: END,
            renew_till: None,
        },
        &client,
        &service,
        CheckedTime::new(NOW, MICROSECONDS).unwrap(),
    )
    .unwrap()
}
fn ap_rep(case: Case) -> Vec<u8> {
    let mut fields = vec![
        field(0, tlv(0x18, b"20231114221320Z")),
        field(1, int(MICROSECONDS)),
    ];
    if case != Case::NoAcceptorSubkey {
        let key = match case {
            Case::ApRepShortKey => vec![0x53; 31],
            Case::ApRepLongKey => vec![0x53; 33],
            _ => ACCEPTOR_KEY.to_vec(),
        };
        fields.push(field(
            2,
            seq(&[
                field(
                    0,
                    int(if case == Case::ApRepWrongEnctype {
                        19
                    } else {
                        20
                    }),
                ),
                field(1, tlv(4, &key)),
            ]),
        ));
    }
    if case != Case::ApRepNoSequence {
        fields.push(field(3, int(SERVER_SEQUENCE as u32)));
    }
    let cipher = krb5::Key::new(20, SESSION_KEY.to_vec())
        .unwrap()
        .encrypt(12, &tlv(0x7b, &seq(&fields)))
        .unwrap();
    let reply = tlv(
        0x6f,
        &seq(&[
            field(0, int(5)),
            field(1, int(15)),
            field(2, encrypted(20, &cipher)),
        ]),
    );
    let mut body = vec![
        0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x12, 1, 2, 2, 2, 0,
    ];
    body.extend(reply);
    let mut token = tlv(0x60, &body);
    if case == Case::ApRepChanged {
        *token.last_mut().unwrap() ^= 1;
    }
    if case == Case::ApRepTooLong {
        token.resize(sasl::MAX_CONTROL_TOKEN_BYTES + 1, 0);
    }
    token
}
fn der(bytes: &[u8]) -> (u8, &[u8], &[u8]) {
    let (header, len) = if bytes[1] < 128 {
        (2, bytes[1] as usize)
    } else {
        let count = (bytes[1] & 127) as usize;
        (
            2 + count,
            bytes[2..2 + count]
                .iter()
                .fold(0usize, |n, b| n * 256 + *b as usize),
        )
    };
    (
        bytes[0],
        &bytes[header..header + len],
        &bytes[header + len..],
    )
}
fn der_field(mut fields: &[u8], index: u8) -> &[u8] {
    loop {
        let (tag, bytes, rest) = der(fields);
        if tag == 0xa0 | index {
            return bytes;
        }
        fields = rest;
    }
}
fn initiator_subkey(token: &[u8]) -> Vec<u8> {
    let (_, framed, _) = der(token);
    let (_, _, rest) = der(framed);
    let (_, ap_req, _) = der(&rest[2..]);
    let (_, fields, _) = der(ap_req);
    let (_, encrypted, _) = der(der_field(fields, 4));
    let (_, cipher, _) = der(der_field(encrypted, 2));
    let plain = krb5::Key::new(20, SESSION_KEY.to_vec())
        .unwrap()
        .decrypt(11, cipher)
        .unwrap();
    let (_, authenticator, _) = der(&plain);
    let (_, fields, _) = der(authenticator);
    let (_, key, _) = der(der_field(fields, 6));
    let (_, bytes, _) = der(der_field(key, 1));
    bytes.to_vec()
}
