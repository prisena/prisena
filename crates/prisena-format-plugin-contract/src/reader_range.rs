//! Source-neutral, allocation-free Reader range framing.
//!
//! Decoding bytes never grants source or publication authority. The original
//! native grant must bind the full startup correlation and exact source length.
//! A ReaderDone is provisional; the Host's independent final receipt is not a
//! message on this lane and cannot be minted by this module.

use crate::hdfs_reader::Correlation;

pub const PROTOCOL_VERSION: u16 = 1;
pub const HEADER_BYTES: usize = 468;
pub const MAX_CONTROL_BYTES: usize = 64 * 1024;
pub const MAX_DATA_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_DATA_HEADER_BYTES: usize = 1024;
pub const MAX_RANGE_NANOS: u64 = 30_000_000_000;
const MAGIC: &[u8; 8] = b"PRRANGE1";
const _: () = assert!(HEADER_BYTES <= MAX_CONTROL_BYTES);
const _: () = assert!(HEADER_BYTES <= MAX_DATA_HEADER_BYTES);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Version,
    Build,
    Correlation,
    Sequence,
    State,
    Range,
    Deadline,
    Limit,
    Peer(Failure),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Kind {
    Read = 1,
    Data = 2,
    Finish = 3,
    ReaderDone = 4,
    Cancel = 5,
    Closed = 6,
    Failed = 7,
}
impl Kind {
    fn decode(value: u8) -> Result<Self, Error> {
        match value {
            1 => Ok(Self::Read),
            2 => Ok(Self::Data),
            3 => Ok(Self::Finish),
            4 => Ok(Self::ReaderDone),
            5 => Ok(Self::Cancel),
            6 => Ok(Self::Closed),
            7 => Ok(Self::Failed),
            _ => Err(Error::Frame),
        }
    }
}

/// Closed status codes: no untrusted string or native/authentication error body.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u16)]
pub enum Failure {
    Canceled = 1,
    Expired = 2,
    Unavailable = 3,
    SourceChanged = 4,
    Limit = 5,
    Permission = 6,
    Authentication = 7,
    Protocol = 8,
    Internal = 9,
}
impl Failure {
    pub(crate) fn decode(value: u16) -> Result<Option<Self>, Error> {
        match value {
            0 => Ok(None),
            1 => Ok(Some(Self::Canceled)),
            2 => Ok(Some(Self::Expired)),
            3 => Ok(Some(Self::Unavailable)),
            4 => Ok(Some(Self::SourceChanged)),
            5 => Ok(Some(Self::Limit)),
            6 => Ok(Some(Self::Permission)),
            7 => Ok(Some(Self::Authentication)),
            8 => Ok(Some(Self::Protocol)),
            9 => Ok(Some(Self::Internal)),
            _ => Err(Error::Frame),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Header {
    pub kind: Kind,
    pub correlation: Correlation,
    /// Strictly increasing per admitted lane operation, including finish/cancel.
    pub request: u64,
    /// A separate original lane-attempt identity; never a DN retry allowance.
    pub attempt: u64,
    pub offset: u64,
    pub length: u32,
    /// Frozen CLOCK_MONOTONIC absolute deadline; progress never renews it.
    pub deadline_ns: u64,
    pub failure: Option<Failure>,
    pub body_bytes: u32,
}
impl Header {
    pub fn encode(&self, bytes: &mut [u8; HEADER_BYTES]) -> Result<(), Error> {
        self.validate()?;
        if crate::BUILD_ID.len() != 16 {
            return Err(Error::Build);
        }
        let mut out = Writer { bytes, position: 0 };
        out.put(&((HEADER_BYTES - 4 + self.body_bytes as usize) as u32).to_be_bytes());
        out.put(MAGIC);
        out.put(&PROTOCOL_VERSION.to_be_bytes());
        out.put(&[self.kind as u8, 0]);
        out.put(crate::BUILD_ID.as_bytes());
        for member in correlation_members(&self.correlation) {
            out.put(member);
        }
        out.put(&self.correlation.connection_revision.to_be_bytes());
        out.put(&self.request.to_be_bytes());
        out.put(&self.attempt.to_be_bytes());
        out.put(&self.offset.to_be_bytes());
        out.put(&self.length.to_be_bytes());
        out.put(&self.deadline_ns.to_be_bytes());
        out.put(&self.failure.map_or(0, |value| value as u16).to_be_bytes());
        out.put(&[0; 2]);
        out.put(&self.body_bytes.to_be_bytes());
        Ok(())
    }

    /// Read exactly HEADER_BYTES into already-paid control storage. The declared
    /// body is preflighted here BEFORE any payload read or owned allocation.
    pub fn decode(bytes: &[u8; HEADER_BYTES]) -> Result<Self, Error> {
        let mut input = Reader { bytes, position: 0 };
        let declared = u32::from_be_bytes(input.take());
        if &input.take::<8>() != MAGIC {
            return Err(Error::Frame);
        }
        if u16::from_be_bytes(input.take()) != PROTOCOL_VERSION {
            return Err(Error::Version);
        }
        let kind = Kind::decode(input.take::<1>()[0])?;
        if input.take::<1>() != [0] {
            return Err(Error::Frame);
        }
        if input.take::<16>().as_slice() != crate::BUILD_ID.as_bytes() {
            return Err(Error::Build);
        }
        let correlation = Correlation {
            launch_nonce: input.take(),
            reader_epoch: input.take(),
            format_worker_epoch: input.take(),
            format_worker_readiness: input.take(),
            job: input.take(),
            connection: input.take(),
            binding: input.take(),
            source: input.take(),
            source_readiness: input.take(),
            witness_fingerprint: input.take(),
            credential_generation: input.take(),
            funding_partition: input.take(),
            connection_revision: u64::from_be_bytes(input.take()),
        };
        let request = u64::from_be_bytes(input.take());
        let attempt = u64::from_be_bytes(input.take());
        let offset = u64::from_be_bytes(input.take());
        let length = u32::from_be_bytes(input.take());
        let deadline_ns = u64::from_be_bytes(input.take());
        let failure = Failure::decode(u16::from_be_bytes(input.take()))?;
        if input.take::<2>() != [0; 2] {
            return Err(Error::Frame);
        }
        let body_bytes = u32::from_be_bytes(input.take());
        let header = Self {
            kind,
            correlation,
            request,
            attempt,
            offset,
            length,
            deadline_ns,
            failure,
            body_bytes,
        };
        header.validate()?;
        if declared as usize != HEADER_BYTES - 4 + body_bytes as usize {
            return Err(Error::Frame);
        }
        Ok(header)
    }

    fn validate(&self) -> Result<(), Error> {
        validate_correlation(&self.correlation)?;
        if self.request == 0 || self.attempt == 0 {
            return Err(Error::Sequence);
        }
        if self.deadline_ns == 0 {
            return Err(Error::Deadline);
        }
        match self.kind {
            Kind::Read | Kind::Data => {
                if self.length == 0
                    || self.length as usize > MAX_DATA_BYTES
                    || self.offset.checked_add(self.length as u64).is_none()
                    || self.failure.is_some()
                    || self.body_bytes
                        != if self.kind == Kind::Data {
                            self.length
                        } else {
                            0
                        }
                {
                    return Err(Error::Range);
                }
            }
            Kind::Failed => {
                if self.failure.is_none() || self.body_bytes != 0 {
                    return Err(Error::Frame);
                }
            }
            Kind::Finish | Kind::ReaderDone | Kind::Cancel | Kind::Closed => {
                if self.offset != 0
                    || self.length != 0
                    || self.body_bytes != 0
                    || self.failure.is_some()
                {
                    return Err(Error::Frame);
                }
            }
        }
        Ok(())
    }

    /// A response must echo every original member, not only request or source.
    pub fn verify_reply(&self, request: &Header, now_ns: u64) -> Result<(), Error> {
        if self.correlation != request.correlation {
            return Err(Error::Correlation);
        }
        if self.request != request.request || self.attempt != request.attempt {
            return Err(Error::Sequence);
        }
        if self.offset != request.offset
            || self.length != request.length
            || self.deadline_ns != request.deadline_ns
        {
            return Err(Error::Range);
        }
        if now_ns >= request.deadline_ns {
            return Err(Error::Deadline);
        }
        if self.kind == Kind::Failed {
            return Err(Error::Peer(self.failure.ok_or(Error::Frame)?));
        }
        let expected = match request.kind {
            Kind::Read => Kind::Data,
            Kind::Finish => Kind::ReaderDone,
            Kind::Cancel => Kind::Closed,
            _ => return Err(Error::State),
        };
        if self.kind != expected {
            return Err(Error::State);
        }
        Ok(())
    }
}

/// Descriptive limits from the exact native source grant. This value is not an
/// account payment, descriptor ticket, current-authority check or final receipt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrozenSource {
    pub correlation: Correlation,
    pub length: u64,
    pub operation_deadline_ns: u64,
    pub generation_deadline_ns: u64,
    pub remaining_range_requests: u32,
    pub remaining_ipc_stream_bytes: u64,
}
impl FrozenSource {
    pub fn validate(&self, now_ns: u64) -> Result<(), Error> {
        validate_correlation(&self.correlation)?;
        if self.length > i64::MAX as u64 {
            return Err(Error::Range);
        }
        if self.remaining_range_requests == 0
            || self.remaining_range_requests > 20_000
            || self.remaining_ipc_stream_bytes < (2 * HEADER_BYTES) as u64
        {
            return Err(Error::Limit);
        }
        if now_ns >= self.deadline_ns() {
            return Err(Error::Deadline);
        }
        Ok(())
    }
    pub fn deadline_ns(&self) -> u64 {
        self.operation_deadline_ns.min(self.generation_deadline_ns)
    }
}

/// One serial lane's monotonic state. It grants no IO or resource authority.
/// There is no replay, retry, reopen or reset method.
pub struct Sequence {
    source: FrozenSource,
    last_request: u64,
    last_attempt: u64,
    ranges: u32,
    finishing: bool,
    current: Option<Header>,
    busy: bool,
}
impl Sequence {
    pub fn new(source: FrozenSource, now_ns: u64) -> Result<Self, Error> {
        source.validate(now_ns)?;
        Ok(Self {
            source,
            last_request: 0,
            last_attempt: 0,
            ranges: 0,
            finishing: false,
            current: None,
            busy: false,
        })
    }
    pub fn next_read(&mut self, offset: u64, length: usize, now_ns: u64) -> Result<Header, Error> {
        let request = self.next(Kind::Read, offset, length, now_ns)?;
        self.admit(&request, now_ns)?;
        Ok(request)
    }
    pub fn next_finish(&mut self, now_ns: u64) -> Result<Header, Error> {
        let request = self.next(Kind::Finish, 0, 0, now_ns)?;
        self.admit(&request, now_ns)?;
        Ok(request)
    }
    pub fn next_cancel(&mut self, now_ns: u64) -> Result<Header, Error> {
        let request = self.next(Kind::Cancel, 0, 0, now_ns)?;
        self.admit(&request, now_ns)?;
        Ok(request)
    }
    fn next(&self, kind: Kind, offset: u64, length: usize, now_ns: u64) -> Result<Header, Error> {
        Ok(Header {
            kind,
            correlation: self.source.correlation,
            request: self.last_request.checked_add(1).ok_or(Error::Sequence)?,
            attempt: self.last_attempt.checked_add(1).ok_or(Error::Sequence)?,
            offset,
            length: u32::try_from(length).map_err(|_| Error::Range)?,
            deadline_ns: now_ns
                .checked_add(MAX_RANGE_NANOS)
                .ok_or(Error::Deadline)?
                .min(self.source.deadline_ns()),
            failure: None,
            body_bytes: 0,
        })
    }
    /// Reader-side request admission before dispatch/queue/allocation. The IO
    /// controller cannot admit a second operation before exact completion.
    pub fn admit(&mut self, request: &Header, now_ns: u64) -> Result<(), Error> {
        request.validate()?;
        if self.finishing || self.busy {
            return Err(Error::State);
        }
        if request.correlation != self.source.correlation {
            return Err(Error::Correlation);
        }
        if request.request != self.last_request.checked_add(1).ok_or(Error::Sequence)?
            || request.attempt <= self.last_attempt
        {
            return Err(Error::Sequence);
        }
        if now_ns >= request.deadline_ns
            || request.deadline_ns > self.source.deadline_ns()
            || request.deadline_ns > now_ns.checked_add(MAX_RANGE_NANOS).ok_or(Error::Deadline)?
        {
            return Err(Error::Deadline);
        }
        match request.kind {
            Kind::Read => {
                if request
                    .offset
                    .checked_add(request.length as u64)
                    .ok_or(Error::Range)?
                    > self.source.length
                {
                    return Err(Error::Range);
                }
                let ranges = self.ranges.checked_add(1).ok_or(Error::Limit)?;
                if ranges > self.source.remaining_range_requests {
                    return Err(Error::Limit);
                }
                self.ranges = ranges;
            }
            Kind::Finish | Kind::Cancel => self.finishing = true,
            _ => return Err(Error::State),
        }
        self.last_request = request.request;
        self.last_attempt = request.attempt;
        self.current = Some(*request);
        self.busy = true;
        Ok(())
    }
    /// Call only after complete protected range delivery or the finite terminal
    /// report has actually been sent/received. Failure has no reset path.
    pub fn complete(&mut self, request: &Header) -> Result<(), Error> {
        if !self.busy
            || self.current != Some(*request)
            || request.correlation != self.source.correlation
        {
            return Err(Error::Sequence);
        }
        self.busy = false;
        Ok(())
    }
    /// Correlate a delayed owner-seal completion against the exact most recent
    /// completed range. This state check alone is not current native authority.
    pub fn verify_completed(&self, request: &Header) -> Result<(), Error> {
        if self.busy || self.finishing || request.kind != Kind::Read {
            return Err(Error::State);
        }
        if self.current != Some(*request) {
            return Err(Error::Sequence);
        }
        Ok(())
    }
}

fn validate_correlation(correlation: &Correlation) -> Result<(), Error> {
    if correlation.connection_revision == 0
        || correlation_members(correlation)
            .iter()
            .any(|member| member.iter().all(|byte| *byte == 0))
    {
        return Err(Error::Correlation);
    }
    Ok(())
}
pub(crate) fn correlation_members(value: &Correlation) -> [&[u8; 32]; 12] {
    [
        &value.launch_nonce,
        &value.reader_epoch,
        &value.format_worker_epoch,
        &value.format_worker_readiness,
        &value.job,
        &value.connection,
        &value.binding,
        &value.source,
        &value.source_readiness,
        &value.witness_fingerprint,
        &value.credential_generation,
        &value.funding_partition,
    ]
}
struct Reader<'a> {
    bytes: &'a [u8; HEADER_BYTES],
    position: usize,
}
impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let mut value = [0; N];
        value.copy_from_slice(&self.bytes[self.position..self.position + N]);
        self.position += N;
        value
    }
}
struct Writer<'a> {
    bytes: &'a mut [u8; HEADER_BYTES],
    position: usize,
}
impl Writer<'_> {
    fn put(&mut self, value: &[u8]) {
        self.bytes[self.position..self.position + value.len()].copy_from_slice(value);
        self.position += value.len();
    }
}
