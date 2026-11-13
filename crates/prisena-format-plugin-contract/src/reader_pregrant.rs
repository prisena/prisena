//! Fixed typed same-lane Reader metadata pregrant (ADR-0259/0271). Decoding is
//! descriptive only; it creates no Job, producer, account, Source or payment.
use crate::{
    grpc::{DESCRIPTOR_TICKET_BYTES, valid_descriptor_ticket},
    reader_metadata_header::MAX_INPUT_BYTES,
};
pub const PREGRANT_FRAME_BYTES: usize = 144;
const MAGIC: &[u8; 8] = b"PRMPREG1";
const _: () = assert!(PREGRANT_FRAME_BYTES <= crate::reader_grant::MAX_PENDING_DESCRIPTOR_BYTES);
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Build,
    Kind,
    Ticket,
    Nonce,
    Extent,
    Rights,
    Ordinal,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Kind {
    Metadata = 1,
    Ready = 2,
    Rejected = 3,
}
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct PregrantFrame {
    pub kind: Kind,
    pub ticket: [u8; DESCRIPTOR_TICKET_BYTES],
    pub operation_pregrant: [u8; 32],
    pub header_sha256: [u8; 32],
    pub whole_input_bytes: u64,
    /// Same authenticated connection dispatch order; never source or currency.
    pub dispatch_ordinal: u64,
}
impl std::fmt::Debug for PregrantFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReaderMetadataPregrant")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}
impl PregrantFrame {
    fn validate(&self) -> Result<(), Error> {
        let ticket = std::str::from_utf8(&self.ticket).map_err(|_| Error::Ticket)?;
        if !valid_descriptor_ticket(ticket) {
            return Err(Error::Ticket);
        }
        if self.operation_pregrant == [0; 32] || self.header_sha256 == [0; 32] {
            return Err(Error::Nonce);
        }
        if self.whole_input_bytes <= crate::reader_metadata_header::PREFIX_BYTES as u64
            || self.whole_input_bytes > MAX_INPUT_BYTES as u64
        {
            return Err(Error::Extent);
        }
        if self.dispatch_ordinal == 0 {
            return Err(Error::Ordinal);
        }
        Ok(())
    }
    pub fn encode(&self, out: &mut [u8; PREGRANT_FRAME_BYTES]) -> Result<(), Error> {
        self.validate()?;
        if crate::BUILD_ID.len() != 16 {
            return Err(Error::Build);
        }
        out.fill(0);
        out[0..4].copy_from_slice(&140u32.to_be_bytes());
        out[4..12].copy_from_slice(MAGIC);
        out[12..14].copy_from_slice(&2u16.to_be_bytes());
        out[14] = self.kind as u8;
        out[16..32].copy_from_slice(crate::BUILD_ID.as_bytes());
        out[32..64].copy_from_slice(&self.ticket);
        out[64..96].copy_from_slice(&self.operation_pregrant);
        out[96..128].copy_from_slice(&self.header_sha256);
        out[128..136].copy_from_slice(&self.whole_input_bytes.to_be_bytes());
        out[136..144].copy_from_slice(&self.dispatch_ordinal.to_be_bytes());
        Ok(())
    }
    pub fn decode(input: &[u8], actual_rights: usize) -> Result<Self, Error> {
        let input: &[u8; PREGRANT_FRAME_BYTES] = input.try_into().map_err(|_| Error::Frame)?;
        if input[0..4] != 140u32.to_be_bytes()
            || &input[4..12] != MAGIC
            || input[12..14] != 2u16.to_be_bytes()
            || input[15] != 0
        {
            return Err(Error::Frame);
        }
        if input[16..32] != *crate::BUILD_ID.as_bytes() {
            return Err(Error::Build);
        }
        let kind = match input[14] {
            1 => Kind::Metadata,
            2 => Kind::Ready,
            3 => Kind::Rejected,
            _ => return Err(Error::Kind),
        };
        if actual_rights != usize::from(kind == Kind::Metadata) {
            return Err(Error::Rights);
        }
        let frame = Self {
            kind,
            ticket: input[32..64].try_into().map_err(|_| Error::Frame)?,
            operation_pregrant: input[64..96].try_into().map_err(|_| Error::Frame)?,
            header_sha256: input[96..128].try_into().map_err(|_| Error::Frame)?,
            whole_input_bytes: u64::from_be_bytes(
                input[128..136].try_into().map_err(|_| Error::Frame)?,
            ),
            dispatch_ordinal: u64::from_be_bytes(
                input[136..144].try_into().map_err(|_| Error::Frame)?,
            ),
        };
        frame.validate()?;
        Ok(frame)
    }
    /// Pure comparison with independently retained native expectations. It
    /// neither authenticates a peer nor validates/claims the actual sealed FD.
    pub fn same_original(&self, expected: &Self) -> bool {
        self.ticket == expected.ticket
            && self.operation_pregrant == expected.operation_pregrant
            && self.header_sha256 == expected.header_sha256
            && self.whole_input_bytes == expected.whole_input_bytes
            && self.dispatch_ordinal == expected.dispatch_ordinal
    }
}

/// Connection-local ordinal assignment under the EXISTING descriptor-send lock.
/// This is source correlation only; it does not grant money/Source/Job/capacity.
pub struct DispatchOrdinals {
    next: u64,
}
impl DispatchOrdinals {
    pub const fn new() -> Self {
        Self { next: 1 }
    }
    /// Assign once before first attempt; definite WouldBlock keeps the original
    /// frame/ordinal, while abandonment may leave a gap. Exhaustion never wraps.
    pub fn take(&mut self) -> Result<u64, Error> {
        let value = self.next;
        let next = value
            .checked_add(1)
            .filter(|_| value != 0)
            .ok_or(Error::Ordinal)?;
        self.next = next;
        Ok(value)
    }
}
impl Default for DispatchOrdinals {
    fn default() -> Self {
        Self::new()
    }
}
/// One source-owned scalar, bound to the ACTUAL same authenticated lane/epoch.
/// It is neither a nonce cache nor an issuer; actual import remains separate.
#[derive(Default)]
pub struct DispatchHighWater {
    value: u64,
}
impl DispatchHighWater {
    /// Consume before any variable owner. Later rejection never rolls it back.
    pub fn admit(&mut self, ordinal: u64) -> Result<(), Error> {
        if ordinal == 0 || ordinal <= self.value {
            return Err(Error::Ordinal);
        }
        self.value = ordinal;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn original(kind: Kind) -> PregrantFrame {
        PregrantFrame {
            kind,
            ticket: *b"0123456789abcdef0123456789abcdef",
            operation_pregrant: [1; 32],
            header_sha256: [2; 32],
            whole_input_bytes: 4096,
            dispatch_ordinal: 7,
        }
    }
    #[test]
    fn exact_frame_distinguishes_metadata_right_from_no_rights_ready_and_refused() {
        for kind in [Kind::Metadata, Kind::Ready, Kind::Rejected] {
            let expected = original(kind);
            let mut bytes = [0; PREGRANT_FRAME_BYTES];
            expected.encode(&mut bytes).unwrap();
            assert_eq!(&bytes[..4], &140u32.to_be_bytes());
            assert_eq!(
                PregrantFrame::decode(&bytes, usize::from(kind == Kind::Metadata)).unwrap(),
                expected
            );
            for rights in 0..=3 {
                if rights != usize::from(kind == Kind::Metadata) {
                    assert_eq!(PregrantFrame::decode(&bytes, rights), Err(Error::Rights));
                }
            }
        }
    }
    #[test]
    fn malformed_stale_unknown_and_ordinary_ticket_frames_never_decode_as_pregrant() {
        let expected = original(Kind::Metadata);
        let mut bytes = [0; PREGRANT_FRAME_BYTES];
        expected.encode(&mut bytes).unwrap();
        assert_eq!(
            PregrantFrame::decode(expected.ticket.as_slice(), 1),
            Err(Error::Frame)
        );
        assert_eq!(PregrantFrame::decode(&bytes[..136], 1), Err(Error::Frame));
        let mut old = bytes;
        old[12..14].copy_from_slice(&1u16.to_be_bytes());
        assert_eq!(PregrantFrame::decode(&old, 1), Err(Error::Frame));
        let mut zero = bytes;
        zero[136..144].fill(0);
        assert_eq!(PregrantFrame::decode(&zero, 1), Err(Error::Ordinal));
        for at in [0, 4, 12, 14, 15, 16, 32, 64, 96, 128] {
            let mut wrong = bytes;
            match at {
                14 => wrong[14] = 99,
                32 => wrong[32] = b'Z',
                64 => wrong[64..96].fill(0),
                96 => wrong[96..128].fill(0),
                128 => {
                    wrong[128..136].copy_from_slice(&((MAX_INPUT_BYTES as u64) + 1).to_be_bytes())
                }
                _ => wrong[at] ^= 0x80,
            };
            assert!(
                PregrantFrame::decode(&wrong, 1).is_err(),
                "bad field offset {at}"
            );
        }
    }
    #[test]
    fn ready_echo_does_not_define_expected_original_or_create_a_retirement_fact() {
        let expected = original(Kind::Metadata);
        let ready = original(Kind::Ready);
        assert!(ready.same_original(&expected));
        for case in 0..5 {
            let mut wrong = ready;
            match case {
                0 => wrong.ticket[0] = b'f',
                1 => wrong.operation_pregrant[0] ^= 1,
                2 => wrong.header_sha256[0] ^= 1,
                3 => wrong.whole_input_bytes += 1,
                _ => wrong.dispatch_ordinal += 1,
            };
            assert!(!wrong.same_original(&expected));
        }
        assert_eq!(PREGRANT_FRAME_BYTES, 144);
    }
}

#[cfg(test)]
mod ordinal_tests {
    use super::*;
    #[test]
    fn strict_highwater_allows_gaps_more_than64_and_never_forgets_replay() {
        let mut sent = DispatchOrdinals::new();
        let mut received = DispatchHighWater::default();
        for _ in 0..130 {
            let value = sent.take().unwrap();
            received.admit(value).unwrap();
            assert_eq!(received.admit(value), Err(Error::Ordinal));
        }
        assert_eq!(received.admit(1), Err(Error::Ordinal));
        received.admit(200).unwrap();
        assert_eq!(received.admit(199), Err(Error::Ordinal));
        assert_eq!(received.admit(0), Err(Error::Ordinal));
    }
    #[test]
    fn exhausted_assignment_never_wraps_and_wouldblock_retries_keep_same_original() {
        let mut sent = DispatchOrdinals { next: u64::MAX - 1 };
        assert_eq!(sent.take().unwrap(), u64::MAX - 1);
        assert_eq!(sent.take(), Err(Error::Ordinal));
        assert_eq!(sent.take(), Err(Error::Ordinal));
        let mut sent = DispatchOrdinals::new();
        let assigned = sent.take().unwrap();
        let retried = assigned;
        assert_eq!(assigned, retried);
        assert_eq!(sent.take().unwrap(), assigned + 1);
    }
}
