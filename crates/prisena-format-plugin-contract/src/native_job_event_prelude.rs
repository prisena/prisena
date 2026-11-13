//! ADR-0278 fixed reverse event prelude and in-band raw message prefix.
//! These are DATA ONLY: no payer, account, Scope, Source/Ready, constructor,
//! physical retirement, ordinary eligibility or money is produced by decoding.
use crate::{
    grpc::{CONTROL_ENCODED_MESSAGE_BYTES, valid_wire_id},
    reader_pregrant::{self, PregrantFrame},
};
pub const FRAME_BYTES: usize = 1024;
pub const RAW_PREFIX_BYTES: usize = 208;
/// Existing protobuf body contract is unchanged. Prefix is separately paid
/// structural wire storage; aggregate/stream allowances do not increase.
pub const MAX_BODY_BYTES: usize = CONTROL_ENCODED_MESSAGE_BYTES;
/// Private raw transport framing bound, excluding the existing gRPC five bytes.
pub const MAX_RAW_MESSAGE_BYTES: usize = RAW_PREFIX_BYTES + MAX_BODY_BYTES;
const MAGIC: &[u8; 8] = b"PRJBEV01";
const RAW_MAGIC: &[u8; 8] = b"PRJRAW01";
const VERSION: u16 = 1;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Build,
    Kind,
    Identity,
    Sequence,
    Extent,
    Metadata,
    Binding,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Kind {
    Ack = 1,
    Snapshot = 2,
}
impl Kind {
    fn decode(value: u8) -> Result<Self, Error> {
        match value {
            1 => Ok(Self::Ack),
            2 => Ok(Self::Snapshot),
            _ => Err(Error::Kind),
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum RawClass {
    Native = 1,
    RegisteredOrdinary = 2,
}
/// Borrowed independent source facts; amounts/hashes and these public fields
/// cannot create original ownership. Native endpoints compare every field to
/// their actual canonical registered original and its unchanged deadline.
#[derive(Clone, Copy, Debug)]
pub struct Prelude<'a> {
    pub kind: Kind,
    pub metadata: &'a [u8; reader_pregrant::PREGRANT_FRAME_BYTES],
    pub connection_epoch: u64,
    pub event_sequence: u64,
    pub channel_ordinal: u64,
    pub request: u64,
    pub absolute_deadline_ns: u64,
    pub body_bytes: u32,
    pub body_sha256: [u8; 32],
    pub worker_epoch: &'a str,
    pub source_reference: &'a str,
    pub job: Option<&'a str>,
    pub source_correlation_epoch: u64,
}
fn valid_body(bytes: u32) -> bool {
    bytes != 0 && (bytes as usize) <= MAX_BODY_BYTES
}
fn valid_id(value: &str) -> bool {
    valid_wire_id(value, 128)
}
fn check_kind(kind: Kind, request: u64, job: Option<&str>) -> Result<(), Error> {
    if job.is_some_and(|id| !valid_id(id)) {
        return Err(Error::Identity);
    }
    if match kind {
        Kind::Ack => request == 0,
        Kind::Snapshot => request != 0 || job.is_none(),
    } {
        return Err(Error::Sequence);
    }
    Ok(())
}
fn put_id(target: &mut [u8], value: Option<&str>) -> Result<(), Error> {
    if target.len() != 129 {
        return Err(Error::Frame);
    }
    target.fill(0);
    if let Some(value) = value {
        if !valid_id(value) {
            return Err(Error::Identity);
        }
        target[0] = value.len() as u8;
        target[1..1 + value.len()].copy_from_slice(value.as_bytes());
    }
    Ok(())
}
fn id(input: &[u8], required: bool) -> Result<Option<&str>, Error> {
    if input.len() != 129 {
        return Err(Error::Frame);
    }
    let length = usize::from(input[0]);
    if length > 128 || input[1 + length..].iter().any(|b| *b != 0) {
        return Err(Error::Identity);
    }
    if length == 0 {
        return if required {
            Err(Error::Identity)
        } else {
            Ok(None)
        };
    }
    let value = std::str::from_utf8(&input[1..1 + length]).map_err(|_| Error::Identity)?;
    if !valid_id(value) {
        return Err(Error::Identity);
    }
    Ok(Some(value))
}
impl<'a> Prelude<'a> {
    fn validate(&self) -> Result<(), Error> {
        check_kind(self.kind, self.request, self.job)?;
        if self.connection_epoch == 0
            || self.event_sequence == 0
            || self.channel_ordinal == 0
            || self.absolute_deadline_ns == 0
            || self.source_correlation_epoch == 0
        {
            return Err(Error::Sequence);
        }
        if !valid_body(self.body_bytes) || self.body_sha256 == [0; 32] {
            return Err(Error::Extent);
        }
        if !valid_id(self.worker_epoch) || !valid_id(self.source_reference) {
            return Err(Error::Identity);
        }
        // Embedded descriptor grammar only. The outer event datagram has NO rights;
        // this does not assert a new FD or replace the real original 144-byte receipt.
        let metadata = PregrantFrame::decode(self.metadata, 1).map_err(|_| Error::Metadata)?;
        if metadata.kind != reader_pregrant::Kind::Metadata {
            return Err(Error::Metadata);
        }
        Ok(())
    }
    pub fn encode(&self, out: &mut [u8; FRAME_BYTES]) -> Result<(), Error> {
        self.validate()?;
        if crate::BUILD_ID.len() != 16 {
            return Err(Error::Build);
        }
        out.fill(0);
        out[..4].copy_from_slice(&((FRAME_BYTES - 4) as u32).to_be_bytes());
        out[4..12].copy_from_slice(MAGIC);
        out[12..14].copy_from_slice(&VERSION.to_be_bytes());
        out[14] = self.kind as u8;
        out[15] = u8::from(self.job.is_some());
        out[16..32].copy_from_slice(crate::BUILD_ID.as_bytes());
        out[32..176].copy_from_slice(self.metadata);
        out[176..184].copy_from_slice(&self.connection_epoch.to_be_bytes());
        out[184..192].copy_from_slice(&self.event_sequence.to_be_bytes());
        out[192..200].copy_from_slice(&self.channel_ordinal.to_be_bytes());
        out[200..208].copy_from_slice(&self.request.to_be_bytes());
        out[208..216].copy_from_slice(&self.absolute_deadline_ns.to_be_bytes());
        out[216..220].copy_from_slice(&self.body_bytes.to_be_bytes());
        out[220..252].copy_from_slice(&self.body_sha256);
        put_id(&mut out[252..381], Some(self.worker_epoch))?;
        put_id(&mut out[381..510], Some(self.source_reference))?;
        put_id(&mut out[510..639], self.job)?;
        out[639..647].copy_from_slice(&self.source_correlation_epoch.to_be_bytes());
        Ok(())
    }
    pub fn decode(input: &'a [u8]) -> Result<Self, Error> {
        let input: &'a [u8; FRAME_BYTES] = input.try_into().map_err(|_| Error::Frame)?;
        if input[..4] != ((FRAME_BYTES - 4) as u32).to_be_bytes()
            || &input[4..12] != MAGIC
            || input[12..14] != VERSION.to_be_bytes()
            || input[15] > 1
            || input[647..].iter().any(|b| *b != 0)
        {
            return Err(Error::Frame);
        }
        if input[16..32] != *crate::BUILD_ID.as_bytes() {
            return Err(Error::Build);
        }
        let value = Self {
            kind: Kind::decode(input[14])?,
            metadata: input[32..176].try_into().map_err(|_| Error::Frame)?,
            connection_epoch: u64::from_be_bytes(
                input[176..184].try_into().map_err(|_| Error::Frame)?,
            ),
            event_sequence: u64::from_be_bytes(
                input[184..192].try_into().map_err(|_| Error::Frame)?,
            ),
            channel_ordinal: u64::from_be_bytes(
                input[192..200].try_into().map_err(|_| Error::Frame)?,
            ),
            request: u64::from_be_bytes(input[200..208].try_into().map_err(|_| Error::Frame)?),
            absolute_deadline_ns: u64::from_be_bytes(
                input[208..216].try_into().map_err(|_| Error::Frame)?,
            ),
            body_bytes: u32::from_be_bytes(input[216..220].try_into().map_err(|_| Error::Frame)?),
            body_sha256: input[220..252].try_into().map_err(|_| Error::Frame)?,
            worker_epoch: id(&input[252..381], true)?.ok_or(Error::Identity)?,
            source_reference: id(&input[381..510], true)?.ok_or(Error::Identity)?,
            job: id(&input[510..639], false)?,
            source_correlation_epoch: u64::from_be_bytes(
                input[639..647].try_into().map_err(|_| Error::Frame)?,
            ),
        };
        if value.job.is_some() != (input[15] == 1) {
            return Err(Error::Identity);
        }
        value.validate()?;
        Ok(value)
    }
    /// Pure frame binding only; endpoints still select the actual full original.
    pub fn matches_raw(&self, raw: &RawPrefix<'_>, actual_prelude: &[u8; FRAME_BYTES]) -> bool {
        use sha2::{Digest, Sha256};
        raw.class == RawClass::Native
            && raw.kind == self.kind
            && raw.channel_ordinal == self.channel_ordinal
            && raw.event_sequence == self.event_sequence
            && raw.body_bytes == self.body_bytes
            && raw.request == self.request
            && raw.job == self.job
            && raw.prelude_sha256 == <[u8; 32]>::from(Sha256::digest(actual_prelude))
    }
}
/// A registered ordinary marker is descriptive only: the actual Host must
/// look up explicit request/full Job ID and refuse native Job downgrade before
/// payload copy. The class tag itself never chooses free/ordinary processing.
#[derive(Clone, Copy, Debug)]
pub struct RawPrefix<'a> {
    pub class: RawClass,
    pub kind: Kind,
    pub channel_ordinal: u64,
    pub event_sequence: u64,
    pub body_bytes: u32,
    pub request: u64,
    pub job: Option<&'a str>,
    pub prelude_sha256: [u8; 32],
}
impl<'a> RawPrefix<'a> {
    fn validate(&self) -> Result<(), Error> {
        check_kind(self.kind, self.request, self.job)?;
        if self.channel_ordinal == 0 {
            return Err(Error::Sequence);
        }
        if !valid_body(self.body_bytes) {
            return Err(Error::Extent);
        }
        match self.class {
            RawClass::Native if self.event_sequence == 0 || self.prelude_sha256 == [0; 32] => {
                Err(Error::Binding)
            }
            RawClass::RegisteredOrdinary
                if self.event_sequence != 0 || self.prelude_sha256 != [0; 32] =>
            {
                Err(Error::Binding)
            }
            _ => Ok(()),
        }
    }
    pub fn encode(&self, out: &mut [u8; RAW_PREFIX_BYTES]) -> Result<(), Error> {
        self.validate()?;
        out.fill(0);
        out[..8].copy_from_slice(RAW_MAGIC);
        out[8] = 1;
        out[9] = self.class as u8;
        out[10] = self.kind as u8;
        out[12..20].copy_from_slice(&self.channel_ordinal.to_be_bytes());
        out[20..28].copy_from_slice(&self.event_sequence.to_be_bytes());
        out[28..32].copy_from_slice(&self.body_bytes.to_be_bytes());
        out[32..40].copy_from_slice(&self.request.to_be_bytes());
        put_id(&mut out[40..169], self.job)?;
        out[169..201].copy_from_slice(&self.prelude_sha256);
        Ok(())
    }
    pub fn decode(input: &'a [u8]) -> Result<Self, Error> {
        let input: &[u8; RAW_PREFIX_BYTES] = input.try_into().map_err(|_| Error::Frame)?;
        if &input[..8] != RAW_MAGIC
            || input[8] != 1
            || input[11] != 0
            || input[201..].iter().any(|b| *b != 0)
        {
            return Err(Error::Frame);
        }
        let class = match input[9] {
            1 => RawClass::Native,
            2 => RawClass::RegisteredOrdinary,
            _ => return Err(Error::Kind),
        };
        let value = Self {
            class,
            kind: Kind::decode(input[10])?,
            channel_ordinal: u64::from_be_bytes(
                input[12..20].try_into().map_err(|_| Error::Frame)?,
            ),
            event_sequence: u64::from_be_bytes(input[20..28].try_into().map_err(|_| Error::Frame)?),
            body_bytes: u32::from_be_bytes(input[28..32].try_into().map_err(|_| Error::Frame)?),
            request: u64::from_be_bytes(input[32..40].try_into().map_err(|_| Error::Frame)?),
            job: id(&input[40..169], false)?,
            prelude_sha256: input[169..201].try_into().map_err(|_| Error::Frame)?,
        };
        value.validate()?;
        Ok(value)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    fn metadata() -> [u8; 144] {
        let frame = PregrantFrame {
            kind: reader_pregrant::Kind::Metadata,
            ticket: *b"0123456789abcdef0123456789abcdef",
            operation_pregrant: [2; 32],
            header_sha256: [3; 32],
            whole_input_bytes: 4096,
            dispatch_ordinal: 1,
        };
        let mut bytes = [0; 144];
        frame.encode(&mut bytes).unwrap();
        bytes
    }
    fn spec(metadata: &[u8; 144]) -> Prelude<'_> {
        Prelude {
            kind: Kind::Ack,
            metadata,
            connection_epoch: 1,
            event_sequence: 1,
            channel_ordinal: 7,
            request: 11,
            absolute_deadline_ns: 1234,
            body_bytes: 64,
            body_sha256: [4; 32],
            worker_epoch: "epoch",
            source_reference: "source",
            job: Some("job-actual"),
            source_correlation_epoch: 3,
        }
    }
    #[test]
    fn exact_prelude_rawprefix_binding_and_ordinary_selector_shape() {
        let metadata = metadata();
        let spec = spec(&metadata);
        let mut frame = [0; FRAME_BYTES];
        spec.encode(&mut frame).unwrap();
        let decoded = Prelude::decode(&frame).unwrap();
        assert_eq!(decoded.metadata, &metadata);
        let raw = RawPrefix {
            class: RawClass::Native,
            kind: spec.kind,
            channel_ordinal: spec.channel_ordinal,
            event_sequence: spec.event_sequence,
            body_bytes: spec.body_bytes,
            request: spec.request,
            job: spec.job,
            prelude_sha256: Sha256::digest(frame).into(),
        };
        let mut bytes = [0; RAW_PREFIX_BYTES];
        raw.encode(&mut bytes).unwrap();
        let read = RawPrefix::decode(&bytes).unwrap();
        assert!(decoded.matches_raw(&read, &frame));
        let mut wrong = read;
        wrong.channel_ordinal += 1;
        assert!(!decoded.matches_raw(&wrong, &frame));
        let ordinary = RawPrefix {
            class: RawClass::RegisteredOrdinary,
            event_sequence: 0,
            prelude_sha256: [0; 32],
            ..raw
        };
        ordinary.encode(&mut bytes).unwrap();
        assert!(RawPrefix::decode(&bytes).is_ok());
        assert!(!decoded.matches_raw(&ordinary, &frame));
    }
    #[test]
    fn malformed_fixed_fields_tail_padding_build_and_metadata_refuse() {
        let metadata = metadata();
        let spec = spec(&metadata);
        let mut frame = [0; FRAME_BYTES];
        spec.encode(&mut frame).unwrap();
        for offset in [0, 4, 12, 14, 15, 16, 32, 252, 380, 509, 638, 647, 1023] {
            let mut bad = frame;
            bad[offset] ^= 0x80;
            assert!(Prelude::decode(&bad).is_err(), "offset{offset}");
        }
        assert!(Prelude::decode(&frame[..1023]).is_err());
        let mut zero = spec;
        zero.event_sequence = 0;
        assert!(zero.encode(&mut frame).is_err());
        zero = spec;
        zero.body_bytes = (MAX_BODY_BYTES + 1) as u32;
        assert!(zero.encode(&mut frame).is_err());
    }
    #[test]
    fn rejected_ack_may_have_no_job_but_snapshot_must_name_actual_job_and_no_request() {
        let metadata = metadata();
        let mut value = spec(&metadata);
        value.job = None;
        let mut frame = [0; FRAME_BYTES];
        value.encode(&mut frame).unwrap();
        assert!(Prelude::decode(&frame).unwrap().job.is_none());
        value.kind = Kind::Snapshot;
        value.request = 0;
        assert!(value.encode(&mut frame).is_err());
        value.job = Some("job-actual");
        value.encode(&mut frame).unwrap();
        assert!(Prelude::decode(&frame).is_ok());
        value.request = 1;
        assert!(value.encode(&mut frame).is_err());
    }
}
