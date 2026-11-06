//! ADR-0268 fixed private syntax only; descriptors cannot issue money, source
//! generation, an original preparation owner, Ready, Source or a positive profile.
use crate::grpc::valid_wire_id;
pub const FRAME_BYTES: usize = 512;
pub const MEANINGFUL_BYTES: usize = 380;
pub const RESERVED_BYTES: usize = 132;
const MAGIC: &[u8; 8] = b"PRCBAS01";
const EPOCH_BYTES: usize = 128;
const _: () = assert!(MEANINGFUL_BYTES + RESERVED_BYTES == FRAME_BYTES);
pub const HOST_AGGREGATE_CEILING: u64 = 256 * 1024 * 1024;
pub const WORKER_SHARED_CEILING: u64 = 64 * 1024 * 1024;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Kind {
    Prepare = 1,
    Ready = 2,
    Rejected = 3,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum PreparationOwnerKind {
    OriginalOpenPreJob = 1,
    OriginalRetainedCurrent = 2,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u16)]
pub enum Rejection {
    Unavailable = 1,
    Identity = 2,
    Capacity = 3,
    Replay = 4,
    Deadline = 5,
    Accounting = 6,
    Malformed = 7,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Version,
    Kind,
    Build,
    Identity,
    Capacity,
    Owner,
    Deadline,
    Reason,
    Rights,
    Ancillary,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Frame<'a> {
    pub kind: Kind,
    pub worker_epoch: &'a str,
    pub connection_epoch: u64,
    pub control_generation: [u8; 32],
    pub bulk_generation: [u8; 32],
    pub base_nonce: [u8; 32],
    pub profile_digest: [u8; 32],
    pub host_predebited_bytes: u64,
    pub worker_predebited_bytes: u64,
    pub worker_control_bytes: u64,
    pub worker_bulk_bytes: u64,
    pub worker_shared_bytes: u64,
    pub preparation_owner: PreparationOwnerKind,
    pub preparation_nonce: [u8; 32],
    pub preparation_deadline_ns: u64,
    pub rejection: Option<Rejection>,
}
impl Frame<'_> {
    fn validate(&self) -> Result<(), Error> {
        if !valid_wire_id(self.worker_epoch, EPOCH_BYTES) || self.connection_epoch == 0 {
            return Err(Error::Identity);
        }
        if [
            self.control_generation,
            self.bulk_generation,
            self.base_nonce,
            self.profile_digest,
        ]
        .contains(&[0; 32])
        {
            return Err(Error::Identity);
        }
        if self.preparation_nonce == [0; 32] {
            return Err(Error::Owner);
        }
        if self.preparation_deadline_ns == 0 {
            return Err(Error::Deadline);
        }
        if (self.kind == Kind::Rejected) != self.rejection.is_some() {
            return Err(Error::Reason);
        }
        let worker = self
            .worker_control_bytes
            .checked_add(self.worker_bulk_bytes)
            .and_then(|v| v.checked_add(self.worker_shared_bytes))
            .ok_or(Error::Capacity)?;
        let total = self
            .host_predebited_bytes
            .checked_add(self.worker_predebited_bytes)
            .ok_or(Error::Capacity)?;
        if self.host_predebited_bytes == 0
            || self.worker_predebited_bytes == 0
            || self.worker_control_bytes == 0
            || self.worker_bulk_bytes == 0
            || self.worker_shared_bytes == 0
            || worker != self.worker_predebited_bytes
            || worker > WORKER_SHARED_CEILING
            || total > HOST_AGGREGATE_CEILING
        {
            return Err(Error::Capacity);
        }
        Ok(())
    }
    /// Validate completely before touching output; encoding is not prepayment.
    pub fn encode(&self, output: &mut [u8; FRAME_BYTES]) -> Result<(), Error> {
        self.validate()?;
        output.fill(0);
        output[..4].copy_from_slice(&508u32.to_be_bytes());
        output[4..12].copy_from_slice(MAGIC);
        output[12..14].copy_from_slice(&1u16.to_be_bytes());
        output[14] = self.kind as u8;
        output[16..32].copy_from_slice(crate::BUILD_ID.as_bytes());
        output[32] = self.worker_epoch.len() as u8;
        output[33..33 + self.worker_epoch.len()].copy_from_slice(self.worker_epoch.as_bytes());
        output[161..169].copy_from_slice(&self.connection_epoch.to_be_bytes());
        output[169..201].copy_from_slice(&self.control_generation);
        output[201..233].copy_from_slice(&self.bulk_generation);
        output[233..265].copy_from_slice(&self.base_nonce);
        output[265..297].copy_from_slice(&self.profile_digest);
        for (at, value) in [
            (297, self.host_predebited_bytes),
            (305, self.worker_predebited_bytes),
            (313, self.worker_control_bytes),
            (321, self.worker_bulk_bytes),
            (329, self.worker_shared_bytes),
        ] {
            output[at..at + 8].copy_from_slice(&value.to_be_bytes());
        }
        output[337] = self.preparation_owner as u8;
        output[338..370].copy_from_slice(&self.preparation_nonce);
        output[370..378].copy_from_slice(&self.preparation_deadline_ns.to_be_bytes());
        output[378..380].copy_from_slice(&self.rejection.map_or(0, |r| r as u16).to_be_bytes());
        Ok(())
    }
    /// Correlate every original field, excluding only reply kind/rejection.
    /// Equality cannot supply actual source generation or original ownership.
    pub fn same_binding(&self, expected: &Frame<'_>) -> bool {
        self.worker_epoch == expected.worker_epoch
            && self.connection_epoch == expected.connection_epoch
            && self.control_generation == expected.control_generation
            && self.bulk_generation == expected.bulk_generation
            && self.base_nonce == expected.base_nonce
            && self.profile_digest == expected.profile_digest
            && self.host_predebited_bytes == expected.host_predebited_bytes
            && self.worker_predebited_bytes == expected.worker_predebited_bytes
            && self.worker_control_bytes == expected.worker_control_bytes
            && self.worker_bulk_bytes == expected.worker_bulk_bytes
            && self.worker_shared_bytes == expected.worker_shared_bytes
            && self.preparation_owner == expected.preparation_owner
            && self.preparation_nonce == expected.preparation_nonce
            && self.preparation_deadline_ns == expected.preparation_deadline_ns
    }
    pub fn is_reply_for(&self, expected: &Frame<'_>) -> bool {
        expected.kind == Kind::Prepare
            && matches!(self.kind, Kind::Ready | Kind::Rejected)
            && self.same_binding(expected)
    }
}
impl<'a> Frame<'a> {
    /// Borrow fixed raw bytes only. The caller supplies actual recvmsg evidence;
    /// this parser cannot turn a count/flag into native ownership or authority.
    pub fn decode(
        input: &'a [u8],
        actual_rights: usize,
        unexpected_ancillary: bool,
    ) -> Result<Self, Error> {
        if actual_rights != 0 {
            return Err(Error::Rights);
        }
        if unexpected_ancillary {
            return Err(Error::Ancillary);
        }
        let input: &[u8; FRAME_BYTES] = input.try_into().map_err(|_| Error::Frame)?;
        if input[..4] != 508u32.to_be_bytes()
            || &input[4..12] != MAGIC
            || input[15] != 0
            || input[MEANINGFUL_BYTES..].iter().any(|v| *v != 0)
        {
            return Err(Error::Frame);
        }
        if input[12..14] != 1u16.to_be_bytes() {
            return Err(Error::Version);
        }
        if input[16..32] != *crate::BUILD_ID.as_bytes() {
            return Err(Error::Build);
        }
        let kind = match input[14] {
            1 => Kind::Prepare,
            2 => Kind::Ready,
            3 => Kind::Rejected,
            _ => return Err(Error::Kind),
        };
        let n = input[32] as usize;
        if n == 0 || n > EPOCH_BYTES || input[33 + n..161].iter().any(|v| *v != 0) {
            return Err(Error::Identity);
        }
        let worker_epoch = std::str::from_utf8(&input[33..33 + n]).map_err(|_| Error::Identity)?;
        let number = |at: usize| -> Result<u64, Error> {
            Ok(u64::from_be_bytes(
                input[at..at + 8].try_into().map_err(|_| Error::Frame)?,
            ))
        };
        let bytes = |at: usize| -> Result<[u8; 32], Error> {
            input[at..at + 32].try_into().map_err(|_| Error::Frame)
        };
        let preparation_owner = match input[337] {
            1 => PreparationOwnerKind::OriginalOpenPreJob,
            2 => PreparationOwnerKind::OriginalRetainedCurrent,
            _ => return Err(Error::Owner),
        };
        let reason = u16::from_be_bytes(input[378..380].try_into().map_err(|_| Error::Frame)?);
        let rejection = match reason {
            0 => None,
            1 => Some(Rejection::Unavailable),
            2 => Some(Rejection::Identity),
            3 => Some(Rejection::Capacity),
            4 => Some(Rejection::Replay),
            5 => Some(Rejection::Deadline),
            6 => Some(Rejection::Accounting),
            7 => Some(Rejection::Malformed),
            _ => return Err(Error::Reason),
        };
        let result = Self {
            kind,
            worker_epoch,
            connection_epoch: number(161)?,
            control_generation: bytes(169)?,
            bulk_generation: bytes(201)?,
            base_nonce: bytes(233)?,
            profile_digest: bytes(265)?,
            host_predebited_bytes: number(297)?,
            worker_predebited_bytes: number(305)?,
            worker_control_bytes: number(313)?,
            worker_bulk_bytes: number(321)?,
            worker_shared_bytes: number(329)?,
            preparation_owner,
            preparation_nonce: bytes(338)?,
            preparation_deadline_ns: number(370)?,
            rejection,
        };
        result.validate()?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn original() -> Frame<'static> {
        Frame {
            kind: Kind::Prepare,
            worker_epoch: "worker-base",
            connection_epoch: 7,
            control_generation: [1; 32],
            bulk_generation: [2; 32],
            base_nonce: [3; 32],
            profile_digest: [4; 32],
            host_predebited_bytes: 8192,
            worker_predebited_bytes: 4096,
            worker_control_bytes: 1024,
            worker_bulk_bytes: 1024,
            worker_shared_bytes: 2048,
            preparation_owner: PreparationOwnerKind::OriginalOpenPreJob,
            preparation_nonce: [5; 32],
            preparation_deadline_ns: 9_000_000_000,
            rejection: None,
        }
    }
    fn encoded() -> [u8; FRAME_BYTES] {
        let mut b = [0; FRAME_BYTES];
        original().encode(&mut b).unwrap();
        b
    }
    #[test]
    fn fixed512_exact_offsets_borrowed_roundtrip_and_both_original_owner_kinds() {
        for owner in [
            PreparationOwnerKind::OriginalOpenPreJob,
            PreparationOwnerKind::OriginalRetainedCurrent,
        ] {
            let mut f = original();
            f.preparation_owner = owner;
            let mut b = [0; FRAME_BYTES];
            f.encode(&mut b).unwrap();
            assert_eq!(&b[..4], &508u32.to_be_bytes());
            assert_eq!(&b[4..12], b"PRCBAS01");
            assert_eq!(&b[12..14], &1u16.to_be_bytes());
            assert_eq!(b[337], owner as u8);
            assert_eq!(&b[338..370], &[5; 32]);
            assert_eq!(&b[370..378], &9_000_000_000u64.to_be_bytes());
            assert!(b[380..].iter().all(|v| *v == 0));
            let got = Frame::decode(&b, 0, false).unwrap();
            assert_eq!(got, f);
            assert_eq!(
                got.worker_epoch.as_ptr(),
                b[33..].as_ptr(),
                "fixed input is borrowed, never materialized before original lookup"
            );
        }
    }
    #[test]
    fn reply_requires_every_original_field_and_never_means_retirement() {
        let request = original();
        let mut reply = request;
        reply.kind = Kind::Ready;
        assert!(reply.is_reply_for(&request));
        reply.kind = Kind::Rejected;
        reply.rejection = Some(Rejection::Capacity);
        assert!(reply.is_reply_for(&request));
        for field in 0..14 {
            let mut wrong = reply;
            match field {
                0 => wrong.worker_epoch = "other-worker",
                1 => wrong.connection_epoch += 1,
                2 => wrong.control_generation[0] ^= 1,
                3 => wrong.bulk_generation[0] ^= 1,
                4 => wrong.base_nonce[0] ^= 1,
                5 => wrong.profile_digest[0] ^= 1,
                6 => wrong.host_predebited_bytes += 1,
                7 => wrong.worker_predebited_bytes += 1,
                8 => wrong.worker_control_bytes += 1,
                9 => wrong.worker_bulk_bytes += 1,
                10 => wrong.worker_shared_bytes += 1,
                11 => wrong.preparation_owner = PreparationOwnerKind::OriginalRetainedCurrent,
                12 => wrong.preparation_nonce[0] ^= 1,
                _ => wrong.preparation_deadline_ns += 1,
            }
            assert!(!wrong.is_reply_for(&request), "field {field}");
        }
        assert!(!request.is_reply_for(&request));
    }
    #[test]
    fn malformed_prefix_padding_build_and_ancillary_refuse() {
        for at in [0, 4, 12, 14, 15, 16, 32, 160, 380, 511] {
            let mut b = encoded();
            b[at] ^= 0xff;
            assert!(Frame::decode(&b, 0, false).is_err(), "offset {at}");
        }
        let b = encoded();
        assert_eq!(Frame::decode(&b[..511], 0, false), Err(Error::Frame));
        assert_eq!(Frame::decode(&b, 1, false), Err(Error::Rights));
        assert_eq!(Frame::decode(&b, 0, true), Err(Error::Ancillary));
        let mut b = encoded();
        b[33] = 0xff;
        assert_eq!(Frame::decode(&b, 0, false), Err(Error::Identity));
        let mut b = encoded();
        b[32] = 129;
        assert_eq!(Frame::decode(&b, 0, false), Err(Error::Identity));
    }
    #[test]
    fn invalid_originals_overflow_or_unknown_reason_refuse_before_output_mutation() {
        for field in 0..15 {
            let mut f = original();
            match field {
                0 => f.connection_epoch = 0,
                1 => f.control_generation = [0; 32],
                2 => f.bulk_generation = [0; 32],
                3 => f.base_nonce = [0; 32],
                4 => f.profile_digest = [0; 32],
                5 => f.preparation_nonce = [0; 32],
                6 => f.preparation_deadline_ns = 0,
                7 => f.worker_predebited_bytes += 1,
                8 => f.worker_control_bytes = u64::MAX,
                9 => f.host_predebited_bytes = u64::MAX,
                10 => f.worker_bulk_bytes = 0,
                11 => f.worker_shared_bytes = 0,
                12 => f.rejection = Some(Rejection::Capacity),
                13 => f.kind = Kind::Rejected,
                _ => f.worker_epoch = "",
            }
            let mut b = [0xa5; FRAME_BYTES];
            assert!(f.encode(&mut b).is_err(), "field {field}");
            assert_eq!(b, [0xa5; FRAME_BYTES]);
        }
        let mut b = encoded();
        b[337] = 3;
        assert_eq!(Frame::decode(&b, 0, false), Err(Error::Owner));
        let mut b = encoded();
        b[14] = 3;
        b[378..380].copy_from_slice(&8u16.to_be_bytes());
        assert_eq!(Frame::decode(&b, 0, false), Err(Error::Reason));
    }
}
