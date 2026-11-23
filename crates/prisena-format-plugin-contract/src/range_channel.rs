//! Fixed, bounded framing for the private per-Job Range Channel.

use crate::grpc_wire::RangeSourceFacts;

pub const HEADER_BYTES: usize = 48;
pub const MAX_RANGE_BYTES: u32 = 8 * 1024 * 1024;
pub const MAX_UNANSWERED_READS: usize = 8;

const MAGIC: &[u8; 8] = b"PRRANGE2";
const VERSION: u16 = 2;
const PREFIX_PAYLOAD: u32 = HEADER_BYTES as u32 - 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u16)]
pub enum FailureCode {
    Canceled = 1,
    Deadline = 2,
    EndpointUnavailable = 3,
    SourceChanged = 4,
    Limit = 5,
    PermissionDenied = 6,
    Unauthorized = 7,
    Protocol = 8,
    Internal = 9,
    CredentialUnavailable = 10,
    Revoked = 11,
    TrustChanged = 12,
    NotFound = 13,
    CredentialExpired = 14,
    UnsupportedSource = 15,
    ProtectionInsufficient = 16,
    Throttled = 17,
}

impl TryFrom<u16> for FailureCode {
    type Error = InvalidFrame;

    fn try_from(value: u16) -> Result<Self, Self::Error> {
        Ok(match value {
            1 => Self::Canceled,
            2 => Self::Deadline,
            3 => Self::EndpointUnavailable,
            4 => Self::SourceChanged,
            5 => Self::Limit,
            6 => Self::PermissionDenied,
            7 => Self::Unauthorized,
            8 => Self::Protocol,
            9 => Self::Internal,
            10 => Self::CredentialUnavailable,
            11 => Self::Revoked,
            12 => Self::TrustChanged,
            13 => Self::NotFound,
            14 => Self::CredentialExpired,
            15 => Self::UnsupportedSource,
            16 => Self::ProtectionInsufficient,
            17 => Self::Throttled,
            _ => return Err(InvalidFrame),
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u16)]
pub enum LimitAxis {
    RangeLength = 1,
    LogicalRequests = 2,
    PhysicalAttempts = 3,
    SourceBytes = 4,
    WireBytes = 5,
    JobQueue = 6,
    ProcessQueue = 7,
    SignInAttempts = 8,
    DirectoryEntries = 9,
    ProtocolInput = 10,
}

impl TryFrom<u16> for LimitAxis {
    type Error = InvalidFrame;

    fn try_from(value: u16) -> Result<Self, Self::Error> {
        Ok(match value {
            1 => Self::RangeLength,
            2 => Self::LogicalRequests,
            3 => Self::PhysicalAttempts,
            4 => Self::SourceBytes,
            5 => Self::WireBytes,
            6 => Self::JobQueue,
            7 => Self::ProcessQueue,
            8 => Self::SignInAttempts,
            9 => Self::DirectoryEntries,
            10 => Self::ProtocolInput,
            _ => return Err(InvalidFrame),
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Failure {
    pub code: FailureCode,
    pub axis: Option<LimitAxis>,
}

impl Failure {
    /// Public Job failure labels for the facts a Failed frame can carry.
    /// The Host can additionally report protocol-specific refusal detail.
    pub fn operation_labels(self) -> (&'static str, &'static str) {
        match self.code {
            FailureCode::Canceled => ("canceled", "source"),
            FailureCode::Deadline => ("readDeadlineExceeded", "source"),
            FailureCode::EndpointUnavailable => ("sourceUnavailable", "source"),
            FailureCode::SourceChanged => ("sourceChanged", "revision"),
            FailureCode::Limit => match self.axis {
                Some(LimitAxis::RangeLength) => ("readRangeLimit", "range-length"),
                Some(LimitAxis::LogicalRequests) => ("readRequestLimit", "logical-requests"),
                Some(LimitAxis::PhysicalAttempts) => ("readRequestLimit", "physical-attempts"),
                Some(LimitAxis::SourceBytes) => ("readByteLimit", "source-bytes"),
                Some(LimitAxis::WireBytes) => ("readByteLimit", "wire-bytes"),
                Some(LimitAxis::JobQueue) => ("resourceLimit", "job-range-queue"),
                Some(LimitAxis::ProcessQueue) => ("resourceLimit", "process-range-queue"),
                Some(LimitAxis::SignInAttempts) => ("readRequestLimit", "sign-in-attempts"),
                Some(LimitAxis::DirectoryEntries) => ("resourceLimit", "directory-entries"),
                Some(LimitAxis::ProtocolInput) => ("resourceLimit", "protocol-input"),
                None => ("sourceProtocolError", "source"),
            },
            FailureCode::PermissionDenied => ("sourcePermissionDenied", "source"),
            FailureCode::Unauthorized => ("sourceAuthenticationFailed", "credential"),
            FailureCode::Protocol => ("sourceProtocolError", "source"),
            FailureCode::Internal => ("sourceUnavailable", "storage-access"),
            FailureCode::CredentialUnavailable => ("credentialUnavailable", "credential"),
            FailureCode::Revoked => ("connectionRevisionRevoked", "source"),
            FailureCode::TrustChanged => ("sourceTrustChanged", "source"),
            FailureCode::NotFound => ("objectUnavailable", "source"),
            FailureCode::CredentialExpired => ("credentialExpired", "credential"),
            FailureCode::UnsupportedSource => ("unsupportedSource", "source"),
            FailureCode::ProtectionInsufficient => ("sourceProtectionInsufficient", "protection"),
            FailureCode::Throttled => ("sourceUnavailable", "throttled"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Read,
    Data,
    Failed(Failure),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Request {
    pub id: u64,
    pub offset: u64,
    pub length: u32,
    pub deadline_ns: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Header {
    pub kind: Kind,
    pub request: Request,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidFrame;

impl std::fmt::Display for InvalidFrame {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("invalid Range Channel frame")
    }
}

impl std::error::Error for InvalidFrame {}

impl Header {
    /// Check the declared response size before allocating or reading a body.
    pub fn decode(bytes: &[u8; HEADER_BYTES]) -> Result<Self, InvalidFrame> {
        if &bytes[4..12] != MAGIC
            || u16::from_be_bytes(field(bytes, 12)) != VERSION
            || bytes[15] != 0
        {
            return Err(InvalidFrame);
        }
        let code = u16::from_be_bytes(field(bytes, 44));
        let axis = u16::from_be_bytes(field(bytes, 46));
        let kind = match bytes[14] {
            1 if code == 0 && axis == 0 => Kind::Read,
            2 if code == 0 && axis == 0 => Kind::Data,
            3 => Kind::Failed(Failure {
                code: code.try_into()?,
                axis: (axis != 0).then(|| axis.try_into()).transpose()?,
            }),
            _ => return Err(InvalidFrame),
        };
        let header = Self {
            kind,
            request: Request {
                id: u64::from_be_bytes(field(bytes, 16)),
                offset: u64::from_be_bytes(field(bytes, 24)),
                length: u32::from_be_bytes(field(bytes, 32)),
                deadline_ns: u64::from_be_bytes(field(bytes, 36)),
            },
        };
        header.validate()?;
        if u32::from_be_bytes(field(bytes, 0)) != PREFIX_PAYLOAD + header.body_len() {
            return Err(InvalidFrame);
        }
        Ok(header)
    }

    pub fn encode(self) -> Result<[u8; HEADER_BYTES], InvalidFrame> {
        self.validate()?;
        let mut bytes = [0; HEADER_BYTES];
        bytes[..4].copy_from_slice(&(PREFIX_PAYLOAD + self.body_len()).to_be_bytes());
        bytes[4..12].copy_from_slice(MAGIC);
        bytes[12..14].copy_from_slice(&VERSION.to_be_bytes());
        bytes[14] = match self.kind {
            Kind::Read => 1,
            Kind::Data => 2,
            Kind::Failed(failure) => {
                bytes[44..46].copy_from_slice(&(failure.code as u16).to_be_bytes());
                bytes[46..48]
                    .copy_from_slice(&failure.axis.map_or(0, |axis| axis as u16).to_be_bytes());
                3
            }
        };
        bytes[16..24].copy_from_slice(&self.request.id.to_be_bytes());
        bytes[24..32].copy_from_slice(&self.request.offset.to_be_bytes());
        bytes[32..36].copy_from_slice(&self.request.length.to_be_bytes());
        bytes[36..44].copy_from_slice(&self.request.deadline_ns.to_be_bytes());
        Ok(bytes)
    }

    pub fn body_len(self) -> u32 {
        if self.kind == Kind::Data {
            self.request.length
        } else {
            0
        }
    }

    pub fn validate_read(
        self,
        source_len: u64,
        deadline_ns: u64,
        previous_id: u64,
    ) -> Result<Request, InvalidFrame> {
        self.validate()?;
        if self.kind != Kind::Read
            || self.request.id <= previous_id
            || self.request.deadline_ns != deadline_ns
            || self.request.offset + u64::from(self.request.length) > source_len
        {
            return Err(InvalidFrame);
        }
        Ok(self.request)
    }

    pub fn validate_response(self, expected: Request) -> Result<(), InvalidFrame> {
        self.validate()?;
        if self.kind == Kind::Read || self.request != expected {
            return Err(InvalidFrame);
        }
        Ok(())
    }

    fn validate(self) -> Result<(), InvalidFrame> {
        let request = self.request;
        if request.id == 0
            || !(1..=MAX_RANGE_BYTES).contains(&request.length)
            || request.deadline_ns == 0
            || request
                .offset
                .checked_add(u64::from(request.length))
                .is_none()
        {
            return Err(InvalidFrame);
        }
        if let Kind::Failed(failure) = self.kind
            && (failure.code == FailureCode::Limit) != failure.axis.is_some()
        {
            return Err(InvalidFrame);
        }
        Ok(())
    }
}

/// Validate the complete, bounded display evidence carried by a supply.
/// The source Revision is opaque to the Worker.
pub fn valid_source_facts(facts: &RangeSourceFacts) -> bool {
    facts.source_length.is_some()
        && valid_source_name(&facts.source_name, &facts.source_path)
        && [
            (&facts.source_path, 8_192),
            (&facts.source_revision, 1_024),
            (&facts.modified_at, 128),
        ]
        .into_iter()
        .all(|(value, limit)| {
            !value.is_empty()
                && value.len() <= limit
                && value.trim() == value
                && !value.chars().any(char::is_control)
        })
        && chrono::DateTime::parse_from_rfc3339(&facts.modified_at)
            .is_ok_and(|time| time.offset().local_minus_utc() == 0)
}

/// HDFS and S3 display literal file names, including surrounding spaces.
pub fn valid_source_name(name: &str, display_path: &str) -> bool {
    !name.is_empty()
        && name.len() <= 1_024
        && !name.chars().any(char::is_control)
        && (display_path.starts_with("hdfs://")
            || display_path.starts_with("s3://")
            || name.trim() == name)
}

fn field<const N: usize>(bytes: &[u8; HEADER_BYTES], offset: usize) -> [u8; N] {
    bytes[offset..offset + N]
        .try_into()
        .expect("fixed Range Channel field")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_keeps_surrounding_spaces() {
        let hdfs = "hdfs://nn.example:8020/%20events.parquet%20";
        let s3 = "s3://bucket/%20events.parquet%20";
        assert!(valid_source_name(" events.parquet ", hdfs));
        assert!(valid_source_name(" events.parquet ", s3));
        assert!(!valid_source_name("events\n.parquet", s3));
        assert!(!valid_source_name("events\n.parquet", hdfs));
        assert!(!valid_source_name("", hdfs));
        assert!(!valid_source_name(
            " events.parquet ",
            "loopback:///%20events.parquet%20"
        ));
    }

    const REQUEST: Request = Request {
        id: 2,
        offset: 4,
        length: 16,
        deadline_ns: 20,
    };

    fn header(kind: Kind) -> Header {
        Header {
            kind,
            request: REQUEST,
        }
    }

    #[test]
    fn round_trips_layout_and_closed_codes() {
        for kind in [Kind::Read, Kind::Data] {
            let frame = header(kind);
            let bytes = frame.encode().unwrap();
            assert_eq!(&bytes[4..12], b"PRRANGE2");
            assert_eq!(u32::from_be_bytes(field(&bytes, 0)), 44 + frame.body_len());
            assert_eq!(Header::decode(&bytes), Ok(frame));
        }
        for number in 1..=17 {
            let code = FailureCode::try_from(number).unwrap();
            let axis = (code == FailureCode::Limit).then_some(LimitAxis::JobQueue);
            let frame = header(Kind::Failed(Failure { code, axis }));
            assert_eq!(Header::decode(&frame.encode().unwrap()), Ok(frame));
        }
        for number in 1..=10 {
            let axis = LimitAxis::try_from(number).unwrap();
            let frame = header(Kind::Failed(Failure {
                code: FailureCode::Limit,
                axis: Some(axis),
            }));
            assert_eq!(Header::decode(&frame.encode().unwrap()), Ok(frame));
        }
    }

    #[test]
    fn malformed_headers_never_admit_a_body() {
        for (offset, value) in [(3, 45), (4, 0), (13, 1), (14, 4), (15, 1), (45, 1), (47, 1)] {
            for kind in [Kind::Read, Kind::Data] {
                let mut bytes = header(kind).encode().unwrap();
                bytes[offset] = value;
                assert_eq!(Header::decode(&bytes), Err(InvalidFrame), "offset {offset}");
            }
        }
        for (code, axis) in [(0, 0), (5, 0), (5, 11), (6, 1), (18, 0)] {
            let mut bytes = header(Kind::Read).encode().unwrap();
            bytes[14] = 3;
            bytes[45] = code;
            bytes[47] = axis;
            assert_eq!(
                Header::decode(&bytes),
                Err(InvalidFrame),
                "code {code}, axis {axis}"
            );
        }
        for length in [0, MAX_RANGE_BYTES + 1] {
            let mut bytes = header(Kind::Read).encode().unwrap();
            bytes[32..36].copy_from_slice(&length.to_be_bytes());
            assert_eq!(Header::decode(&bytes), Err(InvalidFrame));
        }
    }

    #[test]
    fn read_admission_binds_position_sequence_and_deadline() {
        let read = header(Kind::Read);
        assert_eq!(read.validate_read(20, 20, 1), Ok(REQUEST));
        for (len, deadline, previous) in [(19, 20, 1), (20, 21, 1), (20, 20, 2), (20, 20, 3)] {
            assert_eq!(
                read.validate_read(len, deadline, previous),
                Err(InvalidFrame)
            );
        }
        let mut bytes = read.encode().unwrap();
        bytes[24..32].copy_from_slice(&u64::MAX.to_be_bytes());
        assert_eq!(Header::decode(&bytes), Err(InvalidFrame));
    }

    #[test]
    fn response_must_echo_every_outstanding_request_field() {
        let response = header(Kind::Data);
        assert_eq!(response.validate_response(REQUEST), Ok(()));
        assert_eq!(
            header(Kind::Read).validate_response(REQUEST),
            Err(InvalidFrame)
        );
        for other in [
            Request { id: 3, ..REQUEST },
            Request {
                offset: 5,
                ..REQUEST
            },
            Request {
                length: 17,
                ..REQUEST
            },
            Request {
                deadline_ns: 21,
                ..REQUEST
            },
        ] {
            assert_eq!(response.validate_response(other), Err(InvalidFrame));
        }
    }
}
