//! Versioned source-free retained-current predecode protocol (ADR-0260).
//! Syntax/descriptors only: no account, issuer, Source, Job, payment or fact.
/// Read-only compiled native RPC source family. It is not serialized in the
/// fixed1024 protocol and supplies no current, payer or qualification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum NativeRetainedOperationKind {
    /// Existing ProjectRetained RPC with canonical TransferChunk field2.
    Projection = 1,
    /// Existing FetchResult RPC with canonical TransferChunk.
    FetchResult = 2,
}
use crate::grpc::{CONTROL_ENCODED_MESSAGE_BYTES, valid_wire_id};
pub const FRAME_BYTES: usize = 1024;
const MAGIC: &[u8; 8] = b"PRCPRE01";
const ID_BYTES: usize = 128;
const ID_FIELD_BYTES: usize = 1 + ID_BYTES;
const FIXED_BYTES: usize = 32 + 5 * ID_FIELD_BYTES + 3 * 32 + 5 * 8 + 4;
const RESERVED_BYTES: usize = 207;
const _: () = assert!(FIXED_BYTES == 817 && FIXED_BYTES + RESERVED_BYTES == FRAME_BYTES);
pub const ORIGINAL_LIVE_CEILING: u64 = 128 * 1024 * 1024;
pub const CURRENT_IPC_CEILING: u64 = 64 * 1024 * 1024;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Kind {
    Prepare = 1,
    Ready = 2,
    Rejected = 3,
    ValuesRetired = 4,
    ControlRetired = 5,
}
impl Kind {
    fn ordinal(self) -> u8 {
        match self {
            Self::Prepare | Self::Ready | Self::Rejected => 0,
            Self::ValuesRetired => 1,
            Self::ControlRetired => 2,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Build,
    Kind,
    Ordinal,
    Rights,
    Identity,
    Nonce,
    Deadline,
    Extent,
    Capacity,
    Stream,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Frame<'a> {
    pub kind: Kind,
    pub ordinal: u8,
    pub worker_epoch: &'a str,
    pub window: &'a str,
    pub operation: &'a str,
    pub session: &'a str,
    pub transfer: &'a str,
    pub current_nonce: [u8; 32],
    pub current_profile_digest: [u8; 32],
    pub absolute_deadline_ns: u64,
    /// Complete encoded ordinary request, not just its private JSON body.
    pub encoded_request_bytes: u64,
    pub encoded_request_sha256: [u8; 32],
    /// Actual delegated Worker subshares of the SAME original current call.
    /// Host local ownership is a separate prior part of that same reservation.
    pub live_predebited_bytes: u64,
    pub ipc_predebited_bytes: u64,
    pub connection_epoch: u64,
    /// Genuine reservation from this actual paired BULK h2 connection. The
    /// descriptor is not currency or a substitute for its non-clone owner.
    pub reserved_stream_id: u32,
}
impl Frame<'_> {
    fn ids(&self) -> [&str; 5] {
        [
            self.worker_epoch,
            self.window,
            self.operation,
            self.session,
            self.transfer,
        ]
    }
    fn validate(&self) -> Result<(), Error> {
        if self.ordinal != self.kind.ordinal() {
            return Err(Error::Ordinal);
        }
        if self
            .ids()
            .into_iter()
            .any(|id| !valid_wire_id(id, ID_BYTES))
            || self.connection_epoch == 0
        {
            return Err(Error::Identity);
        }
        if [
            self.current_nonce,
            self.current_profile_digest,
            self.encoded_request_sha256,
        ]
        .contains(&[0; 32])
        {
            return Err(Error::Nonce);
        }
        if self.reserved_stream_id == 0
            || self.reserved_stream_id & 1 == 0
            || self.reserved_stream_id > 0x7fff_ffff
        {
            return Err(Error::Stream);
        }
        if self.absolute_deadline_ns == 0 {
            return Err(Error::Deadline);
        }
        if self.encoded_request_bytes == 0
            || self.encoded_request_bytes > CONTROL_ENCODED_MESSAGE_BYTES as u64
        {
            return Err(Error::Extent);
        }
        if self.live_predebited_bytes == 0
            || self.live_predebited_bytes > ORIGINAL_LIVE_CEILING
            || self.ipc_predebited_bytes == 0
            || self.ipc_predebited_bytes > self.live_predebited_bytes
            || self.ipc_predebited_bytes > CURRENT_IPC_CEILING
        {
            return Err(Error::Capacity);
        }
        Ok(())
    }
    pub fn encode(&self, out: &mut [u8; FRAME_BYTES]) -> Result<(), Error> {
        self.validate()?;
        if crate::BUILD_ID.len() != 16 {
            return Err(Error::Build);
        }
        out.fill(0);
        out[..4].copy_from_slice(&1020u32.to_be_bytes());
        out[4..12].copy_from_slice(MAGIC);
        out[12..14].copy_from_slice(&2u16.to_be_bytes());
        out[14] = self.kind as u8;
        out[15] = self.ordinal;
        out[16..32].copy_from_slice(crate::BUILD_ID.as_bytes());
        let mut at = 32;
        for id in self.ids() {
            out[at] = id.len() as u8;
            out[at + 1..at + 1 + id.len()].copy_from_slice(id.as_bytes());
            at += ID_FIELD_BYTES;
        }
        for value in [self.current_nonce, self.current_profile_digest] {
            out[at..at + 32].copy_from_slice(&value);
            at += 32;
        }
        for value in [self.absolute_deadline_ns, self.encoded_request_bytes] {
            out[at..at + 8].copy_from_slice(&value.to_be_bytes());
            at += 8;
        }
        out[at..at + 32].copy_from_slice(&self.encoded_request_sha256);
        at += 32;
        for value in [
            self.live_predebited_bytes,
            self.ipc_predebited_bytes,
            self.connection_epoch,
        ] {
            out[at..at + 8].copy_from_slice(&value.to_be_bytes());
            at += 8;
        }
        out[at..at + 4].copy_from_slice(&self.reserved_stream_id.to_be_bytes());
        at += 4;
        debug_assert_eq!(at, FIXED_BYTES);
        Ok(())
    }
    /// Pure tuple comparison with previously retained genuine native input.
    /// Peer echoes/descriptors cannot create that input or any retirement fact.
    pub fn same_current(&self, expected: &Self) -> bool {
        self.ids() == expected.ids()
            && self.current_nonce == expected.current_nonce
            && self.current_profile_digest == expected.current_profile_digest
            && self.absolute_deadline_ns == expected.absolute_deadline_ns
            && self.encoded_request_bytes == expected.encoded_request_bytes
            && self.encoded_request_sha256 == expected.encoded_request_sha256
            && self.live_predebited_bytes == expected.live_predebited_bytes
            && self.ipc_predebited_bytes == expected.ipc_predebited_bytes
            && self.connection_epoch == expected.connection_epoch
            && self.reserved_stream_id == expected.reserved_stream_id
    }
}
impl<'a> Frame<'a> {
    pub fn decode(input: &'a [u8], actual_rights: usize) -> Result<Self, Error> {
        if actual_rights != 0 {
            return Err(Error::Rights);
        }
        let input: &[u8; FRAME_BYTES] = input.try_into().map_err(|_| Error::Frame)?;
        if input[..4] != 1020u32.to_be_bytes()
            || &input[4..12] != MAGIC
            || input[12..14] != 2u16.to_be_bytes()
            || input[FIXED_BYTES..].iter().any(|byte| *byte != 0)
        {
            return Err(Error::Frame);
        }
        if input[16..32] != *crate::BUILD_ID.as_bytes() {
            return Err(Error::Build);
        }
        let kind = match input[14] {
            1 => Kind::Prepare,
            2 => Kind::Ready,
            3 => Kind::Rejected,
            4 => Kind::ValuesRetired,
            5 => Kind::ControlRetired,
            _ => return Err(Error::Kind),
        };
        let mut at = 32;
        let mut id = || -> Result<&'a str, Error> {
            let len = input[at] as usize;
            if len == 0
                || len > ID_BYTES
                || input[at + 1 + len..at + ID_FIELD_BYTES]
                    .iter()
                    .any(|byte| *byte != 0)
            {
                return Err(Error::Identity);
            }
            let value =
                std::str::from_utf8(&input[at + 1..at + 1 + len]).map_err(|_| Error::Identity)?;
            at += ID_FIELD_BYTES;
            Ok(value)
        };
        let (worker_epoch, window, operation, session, transfer) =
            (id()?, id()?, id()?, id()?, id()?);
        let current_nonce = input[at..at + 32].try_into().map_err(|_| Error::Frame)?;
        at += 32;
        let current_profile_digest = input[at..at + 32].try_into().map_err(|_| Error::Frame)?;
        at += 32;
        let mut u64at = || -> Result<u64, Error> {
            let value = u64::from_be_bytes(input[at..at + 8].try_into().map_err(|_| Error::Frame)?);
            at += 8;
            Ok(value)
        };
        let absolute_deadline_ns = u64at()?;
        let encoded_request_bytes = u64at()?;
        let encoded_request_sha256 = input[at..at + 32].try_into().map_err(|_| Error::Frame)?;
        at += 32;
        let mut u64at = || -> Result<u64, Error> {
            let value = u64::from_be_bytes(input[at..at + 8].try_into().map_err(|_| Error::Frame)?);
            at += 8;
            Ok(value)
        };
        let live_predebited_bytes = u64at()?;
        let ipc_predebited_bytes = u64at()?;
        let connection_epoch = u64at()?;
        let reserved_stream_id =
            u32::from_be_bytes(input[at..at + 4].try_into().map_err(|_| Error::Frame)?);
        let value = Self {
            kind,
            ordinal: input[15],
            worker_epoch,
            window,
            operation,
            session,
            transfer,
            current_nonce,
            current_profile_digest,
            absolute_deadline_ns,
            encoded_request_bytes,
            encoded_request_sha256,
            live_predebited_bytes,
            ipc_predebited_bytes,
            connection_epoch,
            reserved_stream_id,
        };
        value.validate()?;
        Ok(value)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn original(kind: Kind) -> Frame<'static> {
        Frame {
            kind,
            ordinal: kind.ordinal(),
            worker_epoch: "actual-epoch",
            window: "actual-window",
            operation: "parquet.document",
            session: "session-actual",
            transfer: "projection-actual",
            current_nonce: [1; 32],
            current_profile_digest: [2; 32],
            absolute_deadline_ns: 3,
            encoded_request_bytes: 4096,
            encoded_request_sha256: [4; 32],
            live_predebited_bytes: 32768,
            ipc_predebited_bytes: 16384,
            connection_epoch: 7,
            reserved_stream_id: 3,
        }
    }
    #[test]
    fn exact_current_frame_borrows_ids_and_requires_zero_rights_for_every_kind() {
        for kind in [
            Kind::Prepare,
            Kind::Ready,
            Kind::Rejected,
            Kind::ValuesRetired,
            Kind::ControlRetired,
        ] {
            let expected = original(kind);
            let mut bytes = [0; FRAME_BYTES];
            expected.encode(&mut bytes).unwrap();
            assert_eq!(Frame::decode(&bytes, 0).unwrap(), expected);
            assert_eq!(Frame::decode(&bytes, 1), Err(Error::Rights));
            let decoded = Frame::decode(&bytes, 0).unwrap();
            assert!(
                (bytes.as_ptr() as usize..bytes.as_ptr() as usize + FRAME_BYTES)
                    .contains(&(decoded.worker_epoch.as_ptr() as usize))
            );
            for len in 0..FRAME_BYTES {
                assert!(Frame::decode(&bytes[..len], 0).is_err());
            }
            assert_eq!(bytes[FIXED_BYTES..], [0; RESERVED_BYTES]);
        }
    }
    #[test]
    fn malformed_unknown_old_metadata_and_misordered_kinds_refuse() {
        let mut bytes = [0; FRAME_BYTES];
        original(Kind::Prepare).encode(&mut bytes).unwrap();
        for at in [0, 4, 12, 14, 15, 16, 32, 677, 709, 813, 817, 1023] {
            let mut bad = bytes;
            if matches!(at, 677 | 709) {
                bad[at..at + 32].fill(0);
            } else {
                bad[at] ^= 0x80;
            }
            assert!(Frame::decode(&bad, 0).is_err(), "offset {at}");
        }
        let mut old_version = bytes;
        old_version[12..14].copy_from_slice(&1u16.to_be_bytes());
        assert!(Frame::decode(&old_version, 0).is_err());
        assert!(Frame::decode(&bytes[..crate::reader_pregrant::PREGRANT_FRAME_BYTES], 0).is_err());
        assert!(crate::reader_pregrant::PregrantFrame::decode(&bytes, 0).is_err());
        for kind in [
            Kind::Ready,
            Kind::Rejected,
            Kind::ValuesRetired,
            Kind::ControlRetired,
        ] {
            let bad = Frame {
                ordinal: 99,
                ..original(kind)
            };
            assert_eq!(bad.encode(&mut bytes), Err(Error::Ordinal));
        }
    }
    #[test]
    fn every_original_field_is_independent_and_echoes_mint_nothing() {
        let expected = original(Kind::Prepare);
        let ready = original(Kind::Ready);
        assert!(ready.same_current(&expected));
        for case in 0..14 {
            let mut bad = ready;
            match case {
                0 => bad.worker_epoch = "different-epoch",
                1 => bad.window = "different-window",
                2 => bad.operation = "different.operation",
                3 => bad.session = "different-session",
                4 => bad.transfer = "different-transfer",
                5 => bad.current_nonce[0] ^= 1,
                6 => bad.current_profile_digest[0] ^= 1,
                7 => bad.absolute_deadline_ns += 1,
                8 => bad.encoded_request_bytes += 1,
                9 => bad.encoded_request_sha256[0] ^= 1,
                10 => bad.live_predebited_bytes += 1,
                11 => bad.ipc_predebited_bytes += 1,
                12 => bad.connection_epoch += 1,
                _ => bad.reserved_stream_id += 2,
            }
            assert!(!bad.same_current(&expected));
        }
    }
    #[test]
    fn unsupported_caps_deadlines_and_unpriced_shapes_refuse_before_output_mutation() {
        for case in 0..11 {
            let mut bad = original(Kind::Prepare);
            match case {
                0 => bad.live_predebited_bytes = 0,
                1 => bad.ipc_predebited_bytes = 0,
                2 => bad.ipc_predebited_bytes = bad.live_predebited_bytes + 1,
                3 => bad.live_predebited_bytes = ORIGINAL_LIVE_CEILING + 1,
                4 => {
                    bad.live_predebited_bytes = ORIGINAL_LIVE_CEILING;
                    bad.ipc_predebited_bytes = CURRENT_IPC_CEILING + 1;
                }
                5 => bad.absolute_deadline_ns = 0,
                6 => bad.encoded_request_bytes = CONTROL_ENCODED_MESSAGE_BYTES as u64 + 1,
                7 => bad.connection_epoch = 0,
                8 => bad.reserved_stream_id = 0,
                9 => bad.reserved_stream_id = 2,
                _ => bad.reserved_stream_id = 0x8000_0001,
            }
            let mut bytes = [0x55; FRAME_BYTES];
            assert!(bad.encode(&mut bytes).is_err());
            assert_eq!(bytes, [0x55; FRAME_BYTES]);
        }
    }
}
