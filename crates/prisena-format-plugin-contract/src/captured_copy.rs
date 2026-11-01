//! The captured-copy source (ADR-0242): a complete local copy of one SFTP or
//! FTPS file that the Host transferred, delivered to a Worker as a read-only
//! descriptor with bounded, non-secret provenance.
//!
//! [`CapturedCopyProvenance`] is the one validated form of that provenance.
//! The Host states it on the private wire through
//! [`CapturedCopyProvenance::to_wire`], and the Worker accepts it only through
//! [`CapturedCopyProvenance::from_wire`]; both apply
//! [`CapturedCopyProvenance::validate`], so neither side carries a value the
//! other refuses. It names no credential, pin, user name, local path or
//! authority to connect: the endpoint and the server location are display
//! text that nothing resolves, and the copy itself has no name.
//!
//! Every check it records is observational. None proves that the server file
//! was unchanged during the transfer, that it still equals the copy, or that
//! any snapshot of it exists: the copy's own identity is its content digest.

use std::fmt;

use crate::grpc::wire;

/// `sftp://host:port` or `ftps://host:port`: the capture kernel's own
/// endpoint display bound (`MAX_CAPTURE_ENDPOINT_BYTES`, ADR-0242).
pub const MAX_CAPTURED_COPY_ENDPOINT_DISPLAY_BYTES: usize = 512;
/// The Browser's display ceiling for one raw server name of at most 4,096
/// bytes, which the display of an absolute server path also keeps.
pub const MAX_CAPTURED_COPY_SERVER_PATH_DISPLAY_BYTES: usize = 16_384;
/// A copy's location display: its endpoint display, then the absolute server
/// path's display.
pub const MAX_CAPTURED_COPY_PATH_DISPLAY_BYTES: usize =
    MAX_CAPTURED_COPY_ENDPOINT_DISPLAY_BYTES + MAX_CAPTURED_COPY_SERVER_PATH_DISPLAY_BYTES;
/// A copy is one regular file, whose length is an `off_t`.
pub const MAX_CAPTURED_COPY_BYTES: u64 = i64::MAX as u64;
/// 0001-01-01T00:00:00Z, the earliest RFC 3659 time-val.
pub const MIN_CAPTURED_COPY_MODIFIED_UNIX_SECONDS: i64 = -62_135_596_800;
/// 9999-12-31T23:59:59Z, the latest RFC 3659 time-val.
pub const MAX_CAPTURED_COPY_MODIFIED_UNIX_SECONDS: i64 = 253_402_300_799;
/// 9999-12-31T23:59:59.999Z.
pub const MAX_CAPTURED_COPY_CAPTURE_UNIX_MILLIS: u64 = 253_402_300_799_999;
/// The digest of a copy's content.
pub const CAPTURED_COPY_SHA256_BYTES: usize = 32;

/// The protocol a copy was transferred over.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CapturedCopyProtocol {
    Sftp,
    Ftps,
}

impl CapturedCopyProtocol {
    /// The scheme its endpoint display starts with.
    pub const fn scheme(self) -> &'static str {
        match self {
            Self::Sftp => "sftp://",
            Self::Ftps => "ftps://",
        }
    }
}

/// The precision a server states a modification time with.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CapturedCopyTimePrecision {
    Seconds,
    Milliseconds,
    Nanoseconds,
}

/// The server's modification time of the copied file, as observed unchanged
/// across the transfer.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct CapturedCopyModifiedTime {
    pub unix_seconds: i64,
    /// The sub-second part, below one second and zero beyond its precision.
    pub nanoseconds: u32,
    pub precision: CapturedCopyTimePrecision,
}

/// One observational check the capture passed, in wire order.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum CapturedCopyCheck {
    /// A regular file of the same size and modification time before and
    /// after the transfer.
    SizeAndModifiedTimeUnchanged,
    /// SFTP: the open handle's attributes agreed with the name's when
    /// opened, at every periodic check and after the transfer.
    OpenHandleAgreed,
    /// SFTP: a read at the stated size returned end of file.
    EndOfFileAtSize,
    /// FTPS: TLS close_notify, then end of stream, then a 226 or 250 reply.
    AuthenticatedStreamEnd,
    /// FTPS: the server's `unique` fact was equal before and after.
    UniqueFactUnchanged,
}

/// What a copy's length rests on.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CapturedCopyLengthBasis {
    /// The server stated the exact length before the transfer.
    Exact,
    /// FTPS without SIZE: the authenticated end of the data stream.
    StreamEnd,
}

/// The provenance field a refused value names; never the value itself.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CapturedCopyProvenanceError {
    Protocol,
    EndpointDisplay,
    PathDisplay,
    Size,
    ContentSha256,
    ServerModified,
    CaptureTime,
    Checks,
    LengthBasis,
}

impl CapturedCopyProvenanceError {
    /// A safe subject for a bounded failure or diagnostic.
    pub const fn subject(self) -> &'static str {
        match self {
            Self::Protocol => "protocol",
            Self::EndpointDisplay => "endpoint-display",
            Self::PathDisplay => "path-display",
            Self::Size => "size",
            Self::ContentSha256 => "content-sha256",
            Self::ServerModified => "server-modified",
            Self::CaptureTime => "capture-time",
            Self::Checks => "checks",
            Self::LengthBasis => "length-basis",
        }
    }
}

impl fmt::Display for CapturedCopyProvenanceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid captured copy {}", self.subject())
    }
}

impl std::error::Error for CapturedCopyProvenanceError {}

/// The bounded, non-secret provenance of one captured copy.
#[derive(Clone, Eq, PartialEq)]
pub struct CapturedCopyProvenance {
    pub protocol: CapturedCopyProtocol,
    /// `sftp://host:port` or `ftps://host:port`, the scheme matching the
    /// protocol, for display only.
    pub endpoint_display: String,
    /// Where the copy was read from, for display only: `endpoint_display`
    /// followed by the absolute server path (`sftp://host:22/data/a.parquet`).
    /// A local path, the copy's own included, never has this form.
    pub path_display: String,
    /// The copy's exact length in bytes.
    pub size: u64,
    /// SHA-256 over every byte of the copy, in offset order.
    pub content_sha256: [u8; CAPTURED_COPY_SHA256_BYTES],
    pub server_modified: CapturedCopyModifiedTime,
    /// When the Host began and completed the capture, as its wall clock
    /// read them (Unix milliseconds). Display evidence only: a clock step
    /// can put the completion before the start, and nothing orders them.
    pub capture_started_unix_millis: u64,
    pub capture_completed_unix_millis: u64,
    /// The checks the capture passed: distinct, in ascending order, exactly
    /// the protocol's required checks plus any optional one it performed.
    pub checks: Vec<CapturedCopyCheck>,
    pub length_basis: CapturedCopyLengthBasis,
}

impl CapturedCopyProvenance {
    /// Check every bound and every cross-field rule. SFTP v3 states whole
    /// seconds in 32 bits and an exact size, and its copies pass the size and
    /// time, open-handle and end-of-file checks. FTPS copies pass the size and
    /// time and authenticated-stream checks, plus the `unique` check when the
    /// server stated that fact, and may rest on the authenticated stream end.
    pub fn validate(&self) -> Result<(), CapturedCopyProvenanceError> {
        use CapturedCopyProvenanceError as Error;
        if !valid_endpoint_display(self.protocol, &self.endpoint_display) {
            return Err(Error::EndpointDisplay);
        }
        if !valid_path_display(&self.endpoint_display, &self.path_display) {
            return Err(Error::PathDisplay);
        }
        if self.size > MAX_CAPTURED_COPY_BYTES {
            return Err(Error::Size);
        }
        validate_server_modified(self.protocol, &self.server_modified)?;
        if self.capture_started_unix_millis > MAX_CAPTURED_COPY_CAPTURE_UNIX_MILLIS
            || self.capture_completed_unix_millis > MAX_CAPTURED_COPY_CAPTURE_UNIX_MILLIS
        {
            return Err(Error::CaptureTime);
        }
        let required = required_checks(self.protocol);
        let optional = optional_checks(self.protocol);
        if self.checks.windows(2).any(|pair| pair[0] >= pair[1])
            || !required.iter().all(|check| self.checks.contains(check))
            || !self
                .checks
                .iter()
                .all(|check| required.contains(check) || optional.contains(check))
        {
            return Err(Error::Checks);
        }
        validate_length_basis(self.protocol, self.length_basis)
    }

    /// The copy's content digest as lowercase hexadecimal.
    pub fn content_sha256_hex(&self) -> String {
        hex(&self.content_sha256)
    }

    /// The copy's Revision, `sha256:<hex>`: an identity of the copy's bytes,
    /// never of the server file.
    pub fn content_revision(&self) -> String {
        format!("sha256:{}", self.content_sha256_hex())
    }

    /// This provenance as the private wire states it, with no ticket: the
    /// Host mints the descriptor ticket when it prepares the Submit.
    pub fn to_wire(
        &self,
    ) -> Result<wire::CapturedCopySourceAuthority, CapturedCopyProvenanceError> {
        self.validate()?;
        Ok(wire::CapturedCopySourceAuthority {
            descriptor_ticket: None,
            protocol: match self.protocol {
                CapturedCopyProtocol::Sftp => wire::CapturedCopyProtocol::Sftp,
                CapturedCopyProtocol::Ftps => wire::CapturedCopyProtocol::Ftps,
            } as i32,
            endpoint_display: Some(self.endpoint_display.clone()),
            path_display: Some(self.path_display.clone()),
            size: self.size,
            content_sha256: self.content_sha256.to_vec(),
            server_modified_unix_seconds: Some(self.server_modified.unix_seconds),
            server_modified_nanoseconds: self.server_modified.nanoseconds,
            server_modified_precision: match self.server_modified.precision {
                CapturedCopyTimePrecision::Seconds => wire::CapturedCopyTimePrecision::Seconds,
                CapturedCopyTimePrecision::Milliseconds => {
                    wire::CapturedCopyTimePrecision::Milliseconds
                }
                CapturedCopyTimePrecision::Nanoseconds => {
                    wire::CapturedCopyTimePrecision::Nanoseconds
                }
            } as i32,
            capture_started_unix_millis: Some(self.capture_started_unix_millis),
            capture_completed_unix_millis: Some(self.capture_completed_unix_millis),
            checks: self
                .checks
                .iter()
                .map(|check| wire_check(*check) as i32)
                .collect(),
            length_basis: match self.length_basis {
                CapturedCopyLengthBasis::Exact => wire::CapturedCopyLengthBasis::Exact,
                CapturedCopyLengthBasis::StreamEnd => wire::CapturedCopyLengthBasis::StreamEnd,
            } as i32,
        })
    }

    /// Decode and validate the provenance of a private grant. The descriptor
    /// ticket is the receiver's to check and claim; it is not provenance.
    pub fn from_wire(
        wire: &wire::CapturedCopySourceAuthority,
    ) -> Result<Self, CapturedCopyProvenanceError> {
        use CapturedCopyProvenanceError as Error;
        let protocol = match wire::CapturedCopyProtocol::try_from(wire.protocol) {
            Ok(wire::CapturedCopyProtocol::Sftp) => CapturedCopyProtocol::Sftp,
            Ok(wire::CapturedCopyProtocol::Ftps) => CapturedCopyProtocol::Ftps,
            _ => return Err(Error::Protocol),
        };
        let precision =
            match wire::CapturedCopyTimePrecision::try_from(wire.server_modified_precision) {
                Ok(wire::CapturedCopyTimePrecision::Seconds) => CapturedCopyTimePrecision::Seconds,
                Ok(wire::CapturedCopyTimePrecision::Milliseconds) => {
                    CapturedCopyTimePrecision::Milliseconds
                }
                Ok(wire::CapturedCopyTimePrecision::Nanoseconds) => {
                    CapturedCopyTimePrecision::Nanoseconds
                }
                _ => return Err(Error::ServerModified),
            };
        let length_basis = match wire::CapturedCopyLengthBasis::try_from(wire.length_basis) {
            Ok(wire::CapturedCopyLengthBasis::Exact) => CapturedCopyLengthBasis::Exact,
            Ok(wire::CapturedCopyLengthBasis::StreamEnd) => CapturedCopyLengthBasis::StreamEnd,
            _ => return Err(Error::LengthBasis),
        };
        let checks = wire
            .checks
            .iter()
            .map(|check| match wire::CapturedCopyCheck::try_from(*check) {
                Ok(wire::CapturedCopyCheck::SizeAndModifiedTimeUnchanged) => {
                    Ok(CapturedCopyCheck::SizeAndModifiedTimeUnchanged)
                }
                Ok(wire::CapturedCopyCheck::OpenHandleAgreed) => {
                    Ok(CapturedCopyCheck::OpenHandleAgreed)
                }
                Ok(wire::CapturedCopyCheck::EndOfFileAtSize) => {
                    Ok(CapturedCopyCheck::EndOfFileAtSize)
                }
                Ok(wire::CapturedCopyCheck::AuthenticatedStreamEnd) => {
                    Ok(CapturedCopyCheck::AuthenticatedStreamEnd)
                }
                Ok(wire::CapturedCopyCheck::UniqueFactUnchanged) => {
                    Ok(CapturedCopyCheck::UniqueFactUnchanged)
                }
                _ => Err(Error::Checks),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let provenance = Self {
            protocol,
            endpoint_display: wire
                .endpoint_display
                .clone()
                .ok_or(Error::EndpointDisplay)?,
            path_display: wire.path_display.clone().ok_or(Error::PathDisplay)?,
            size: wire.size,
            content_sha256: wire
                .content_sha256
                .as_slice()
                .try_into()
                .map_err(|_| Error::ContentSha256)?,
            server_modified: CapturedCopyModifiedTime {
                unix_seconds: wire
                    .server_modified_unix_seconds
                    .ok_or(Error::ServerModified)?,
                nanoseconds: wire.server_modified_nanoseconds,
                precision,
            },
            capture_started_unix_millis: wire
                .capture_started_unix_millis
                .ok_or(Error::CaptureTime)?,
            capture_completed_unix_millis: wire
                .capture_completed_unix_millis
                .ok_or(Error::CaptureTime)?,
            checks,
            length_basis,
        };
        provenance.validate()?;
        Ok(provenance)
    }
}

fn wire_check(check: CapturedCopyCheck) -> wire::CapturedCopyCheck {
    match check {
        CapturedCopyCheck::SizeAndModifiedTimeUnchanged => {
            wire::CapturedCopyCheck::SizeAndModifiedTimeUnchanged
        }
        CapturedCopyCheck::OpenHandleAgreed => wire::CapturedCopyCheck::OpenHandleAgreed,
        CapturedCopyCheck::EndOfFileAtSize => wire::CapturedCopyCheck::EndOfFileAtSize,
        CapturedCopyCheck::AuthenticatedStreamEnd => {
            wire::CapturedCopyCheck::AuthenticatedStreamEnd
        }
        CapturedCopyCheck::UniqueFactUnchanged => wire::CapturedCopyCheck::UniqueFactUnchanged,
    }
}

// Server endpoints and paths are display text that diagnostics never carry.
impl fmt::Debug for CapturedCopyProvenance {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CapturedCopyProvenance([REDACTED])")
    }
}

/// The checks every copy over `protocol` passed (ADR-0242 item 4): SFTP the
/// size and time, open-handle and end-of-file checks; FTPS the size and time
/// and authenticated-stream checks.
pub const fn required_checks(protocol: CapturedCopyProtocol) -> &'static [CapturedCopyCheck] {
    match protocol {
        CapturedCopyProtocol::Sftp => &[
            CapturedCopyCheck::SizeAndModifiedTimeUnchanged,
            CapturedCopyCheck::OpenHandleAgreed,
            CapturedCopyCheck::EndOfFileAtSize,
        ],
        CapturedCopyProtocol::Ftps => &[
            CapturedCopyCheck::SizeAndModifiedTimeUnchanged,
            CapturedCopyCheck::AuthenticatedStreamEnd,
        ],
    }
}

/// The checks a copy over `protocol` may add: FTPS's `unique` comparison,
/// when the server stated that fact.
pub const fn optional_checks(protocol: CapturedCopyProtocol) -> &'static [CapturedCopyCheck] {
    match protocol {
        CapturedCopyProtocol::Sftp => &[],
        CapturedCopyProtocol::Ftps => &[CapturedCopyCheck::UniqueFactUnchanged],
    }
}

/// Whether a server modification time can be a copy's provenance over
/// `protocol`: within 0001–9999, below one second, zero beyond its precision,
/// and for SFTP v3 whole seconds within 32 bits. A capture checks this before
/// any data byte, so a copy it admits can always state its provenance.
pub fn validate_server_modified(
    protocol: CapturedCopyProtocol,
    modified: &CapturedCopyModifiedTime,
) -> Result<(), CapturedCopyProvenanceError> {
    let sub_second = match modified.precision {
        CapturedCopyTimePrecision::Seconds => modified.nanoseconds == 0,
        CapturedCopyTimePrecision::Milliseconds => modified.nanoseconds.is_multiple_of(1_000_000),
        CapturedCopyTimePrecision::Nanoseconds => true,
    };
    let in_protocol = match protocol {
        CapturedCopyProtocol::Sftp => {
            modified.precision == CapturedCopyTimePrecision::Seconds
                && (0..=i64::from(u32::MAX)).contains(&modified.unix_seconds)
        }
        CapturedCopyProtocol::Ftps => true,
    };
    if (MIN_CAPTURED_COPY_MODIFIED_UNIX_SECONDS..=MAX_CAPTURED_COPY_MODIFIED_UNIX_SECONDS)
        .contains(&modified.unix_seconds)
        && modified.nanoseconds < 1_000_000_000
        && sub_second
        && in_protocol
    {
        Ok(())
    } else {
        Err(CapturedCopyProvenanceError::ServerModified)
    }
}

/// Whether a copy over `protocol` may rest on `basis`: SFTP states an exact
/// size; only FTPS without SIZE rests on the authenticated stream end.
pub fn validate_length_basis(
    protocol: CapturedCopyProtocol,
    basis: CapturedCopyLengthBasis,
) -> Result<(), CapturedCopyProvenanceError> {
    match (protocol, basis) {
        (CapturedCopyProtocol::Sftp, CapturedCopyLengthBasis::StreamEnd) => {
            Err(CapturedCopyProvenanceError::LengthBasis)
        }
        _ => Ok(()),
    }
}

/// The one endpoint display rule of captured copies, which the capture
/// kernel applies to its requests too: the protocol's scheme, then a
/// non-empty host and port with no user information, path, query, fragment,
/// backslash, whitespace or control character, within the bound. It can name
/// no account and no local file.
pub fn valid_endpoint_display(protocol: CapturedCopyProtocol, value: &str) -> bool {
    value.len() <= MAX_CAPTURED_COPY_ENDPOINT_DISPLAY_BYTES
        && value
            .strip_prefix(protocol.scheme())
            .is_some_and(|host_and_port| {
                !host_and_port.is_empty()
                    && !host_and_port.chars().any(|character| {
                        character.is_control()
                            || character.is_whitespace()
                            || matches!(character, '@' | '/' | '?' | '#' | '\\')
                    })
            })
}

/// A location display: the endpoint display, then an absolute server path's
/// display (`/` first, no NUL, within its bound). A local path cannot pass:
/// it has no endpoint prefix.
fn valid_path_display(endpoint_display: &str, value: &str) -> bool {
    value.len() <= MAX_CAPTURED_COPY_PATH_DISPLAY_BYTES
        && value.strip_prefix(endpoint_display).is_some_and(|path| {
            path.starts_with('/')
                && path.len() <= MAX_CAPTURED_COPY_SERVER_PATH_DISPLAY_BYTES
                && !path.contains('\0')
        })
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        write!(&mut text, "{byte:02x}").expect("writing to String cannot fail");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;

    fn sftp() -> CapturedCopyProvenance {
        CapturedCopyProvenance {
            protocol: CapturedCopyProtocol::Sftp,
            endpoint_display: "sftp://files.example.test:22".into(),
            path_display: "sftp://files.example.test:22/data/orders.parquet".into(),
            size: 4_096,
            content_sha256: [0xab; 32],
            server_modified: CapturedCopyModifiedTime {
                unix_seconds: 1_793_000_000,
                nanoseconds: 0,
                precision: CapturedCopyTimePrecision::Seconds,
            },
            capture_started_unix_millis: 1_793_000_100_000,
            capture_completed_unix_millis: 1_793_000_100_250,
            checks: vec![
                CapturedCopyCheck::SizeAndModifiedTimeUnchanged,
                CapturedCopyCheck::OpenHandleAgreed,
                CapturedCopyCheck::EndOfFileAtSize,
            ],
            length_basis: CapturedCopyLengthBasis::Exact,
        }
    }

    fn ftps() -> CapturedCopyProvenance {
        CapturedCopyProvenance {
            protocol: CapturedCopyProtocol::Ftps,
            endpoint_display: "ftps://[fd00::1]:990".into(),
            path_display: "ftps://[fd00::1]:990/pub/orders.parquet".into(),
            server_modified: CapturedCopyModifiedTime {
                unix_seconds: 1_793_000_000,
                nanoseconds: 123_000_000,
                precision: CapturedCopyTimePrecision::Milliseconds,
            },
            checks: vec![
                CapturedCopyCheck::SizeAndModifiedTimeUnchanged,
                CapturedCopyCheck::AuthenticatedStreamEnd,
                CapturedCopyCheck::UniqueFactUnchanged,
            ],
            length_basis: CapturedCopyLengthBasis::StreamEnd,
            ..sftp()
        }
    }

    fn round_trip(provenance: &CapturedCopyProvenance) -> CapturedCopyProvenance {
        let mut wire = provenance.to_wire().unwrap();
        wire.descriptor_ticket = Some("a".repeat(crate::grpc::DESCRIPTOR_TICKET_BYTES));
        let source = wire::SourceAuthority {
            source_reference: Some("source-copy".into()),
            scope: Some(wire::source_authority::Scope::CapturedCopy(Box::new(wire))),
        };
        let decoded = wire::SourceAuthority::decode(source.encode_to_vec().as_slice()).unwrap();
        let Some(wire::source_authority::Scope::CapturedCopy(copy)) = decoded.scope else {
            panic!("decoded captured copy");
        };
        assert_eq!(
            copy.descriptor_ticket.as_deref(),
            Some("a".repeat(32).as_str())
        );
        CapturedCopyProvenance::from_wire(&copy).unwrap()
    }

    #[test]
    fn provenance_round_trips_the_private_wire_for_both_protocols() {
        for provenance in [sftp(), ftps()] {
            provenance.validate().unwrap();
            assert_eq!(round_trip(&provenance), provenance);
        }
        let provenance = sftp();
        assert_eq!(provenance.content_sha256_hex(), "ab".repeat(32));
        assert_eq!(
            provenance.content_revision(),
            format!("sha256:{}", "ab".repeat(32))
        );
        // A grant states no ticket until the Host prepares its Submit.
        assert!(provenance.to_wire().unwrap().descriptor_ticket.is_none());
    }

    #[test]
    fn provenance_and_its_grant_never_reach_debug_output() {
        let mut provenance = sftp();
        provenance.endpoint_display = "sftp://endpoint-sentinel:22".into();
        provenance.path_display = "sftp://endpoint-sentinel:22/path-sentinel".into();
        let mut wire = provenance.to_wire().unwrap();
        wire.descriptor_ticket = Some("f".repeat(32));
        let source = wire::SourceAuthority {
            source_reference: Some("source-copy".into()),
            scope: Some(wire::source_authority::Scope::CapturedCopy(Box::new(wire))),
        };
        for debug in [format!("{provenance:?}"), format!("{source:?}")] {
            assert!(!debug.contains("sentinel"), "{debug}");
            assert!(!debug.contains(&"f".repeat(32)), "{debug}");
        }
        assert!(format!("{source:?}").contains("CapturedCopySourceAuthority([REDACTED])"));
    }

    #[test]
    fn display_fields_are_bounded_and_name_no_account_or_local_file() {
        use CapturedCopyProvenanceError as Error;
        let endpoint = |value: String| CapturedCopyProvenance {
            path_display: format!("{value}/data/orders.parquet"),
            endpoint_display: value,
            ..sftp()
        };
        let widest = format!(
            "sftp://{}:22",
            "h".repeat(MAX_CAPTURED_COPY_ENDPOINT_DISPLAY_BYTES - "sftp://:22".len())
        );
        assert_eq!(widest.len(), MAX_CAPTURED_COPY_ENDPOINT_DISPLAY_BYTES);
        // The capture kernel's displays, including an SFTP Binding's
        // unbracketed IPv6 literal, cross unchanged.
        for accepted in [
            widest.clone(),
            "sftp://127.0.0.1:1".into(),
            "sftp://files_1.example-test:2222".into(),
            "sftp://[::1]:22".into(),
            "sftp://fd00::1:22".into(),
        ] {
            assert_eq!(endpoint(accepted.clone()).validate(), Ok(()), "{accepted}");
        }
        assert_eq!(ftps().validate(), Ok(()));
        for refused in [
            format!("{widest}2"),
            String::new(),
            "sftp://".into(),
            "files.example.test:22".into(),
            "ftps://files.example.test:22".into(),
            "SFTP://files.example.test:22".into(),
            "sftp://user@files.example.test:22".into(),
            "sftp://files.example.test:22/data".into(),
            "sftp://files.example.test:22?query".into(),
            "sftp://files.example.test:22#fragment".into(),
            "sftp://files\\example:22".into(),
            "sftp://files example:22".into(),
            "sftp://files\texample:22".into(),
            "sftp://files\u{7f}:22".into(),
            "/Users/someone/copy.parquet".into(),
        ] {
            assert_eq!(
                endpoint(refused.clone()).validate(),
                Err(Error::EndpointDisplay),
                "{refused}"
            );
        }
        // The location is the endpoint display, then an absolute server path:
        // a local path, the copy's own included, never validates.
        let path = |value: String| CapturedCopyProvenance {
            path_display: value,
            ..sftp()
        };
        let endpoint = "sftp://files.example.test:22";
        let widest = format!(
            "{endpoint}/{}",
            "p".repeat(MAX_CAPTURED_COPY_SERVER_PATH_DISPLAY_BYTES - 1)
        );
        assert_eq!(path(widest.clone()).validate(), Ok(()));
        assert_eq!(path(format!("{endpoint}/")).validate(), Ok(()));
        assert_eq!(
            path(format!("{endpoint}/名前/\u{fffd}.parquet")).validate(),
            Ok(())
        );
        for refused in [
            format!("{widest}p"),
            String::new(),
            endpoint.to_owned(),
            format!("{endpoint}relative/orders.parquet"),
            format!("{endpoint}/nul\0byte"),
            "/data/orders.parquet".into(),
            "/private/var/folders/xy/T/prisena-captured-copies/copy".into(),
            "sftp://other.example.test:22/data/orders.parquet".into(),
            "ftps://files.example.test:22/data/orders.parquet".into(),
        ] {
            assert_eq!(
                path(refused.clone()).validate(),
                Err(Error::PathDisplay),
                "{refused}"
            );
        }
        // The widest location still fits the bound it states.
        let widest_endpoint = format!(
            "sftp://{}",
            "h".repeat(MAX_CAPTURED_COPY_ENDPOINT_DISPLAY_BYTES - "sftp://".len())
        );
        let widest_location = format!(
            "{widest_endpoint}/{}",
            "p".repeat(MAX_CAPTURED_COPY_SERVER_PATH_DISPLAY_BYTES - 1)
        );
        assert_eq!(widest_location.len(), MAX_CAPTURED_COPY_PATH_DISPLAY_BYTES);
        assert_eq!(
            CapturedCopyProvenance {
                endpoint_display: widest_endpoint,
                path_display: widest_location,
                ..sftp()
            }
            .validate(),
            Ok(())
        );
    }

    /// The per-protocol rules a capture applies before any data byte are the
    /// ones every provenance must meet.
    #[test]
    fn the_shared_rules_are_the_provenance_rules() {
        use CapturedCopyProvenanceError as Error;
        let seconds = CapturedCopyModifiedTime {
            unix_seconds: 1_793_000_000,
            nanoseconds: 0,
            precision: CapturedCopyTimePrecision::Seconds,
        };
        let millis = CapturedCopyModifiedTime {
            nanoseconds: 5_000_000,
            precision: CapturedCopyTimePrecision::Milliseconds,
            ..seconds
        };
        for protocol in [CapturedCopyProtocol::Sftp, CapturedCopyProtocol::Ftps] {
            assert_eq!(validate_server_modified(protocol, &seconds), Ok(()));
            assert_eq!(
                validate_length_basis(protocol, CapturedCopyLengthBasis::Exact),
                Ok(())
            );
            assert!(
                required_checks(protocol)
                    .windows(2)
                    .all(|pair| pair[0] < pair[1])
            );
        }
        assert_eq!(
            validate_server_modified(CapturedCopyProtocol::Sftp, &millis),
            Err(Error::ServerModified)
        );
        assert_eq!(
            validate_server_modified(CapturedCopyProtocol::Ftps, &millis),
            Ok(())
        );
        assert_eq!(
            validate_length_basis(
                CapturedCopyProtocol::Sftp,
                CapturedCopyLengthBasis::StreamEnd
            ),
            Err(Error::LengthBasis)
        );
        assert_eq!(
            validate_length_basis(
                CapturedCopyProtocol::Ftps,
                CapturedCopyLengthBasis::StreamEnd
            ),
            Ok(())
        );
        assert_eq!(optional_checks(CapturedCopyProtocol::Sftp), &[]);
        assert_eq!(
            optional_checks(CapturedCopyProtocol::Ftps),
            &[CapturedCopyCheck::UniqueFactUnchanged]
        );
    }

    #[test]
    fn times_digest_and_size_are_bounded() {
        use CapturedCopyProvenanceError as Error;
        let modified = |unix_seconds: i64, nanoseconds: u32, precision| CapturedCopyProvenance {
            server_modified: CapturedCopyModifiedTime {
                unix_seconds,
                nanoseconds,
                precision,
            },
            ..ftps()
        };
        use CapturedCopyTimePrecision::{Milliseconds, Nanoseconds, Seconds};
        for accepted in [
            modified(MIN_CAPTURED_COPY_MODIFIED_UNIX_SECONDS, 0, Seconds),
            modified(
                MAX_CAPTURED_COPY_MODIFIED_UNIX_SECONDS,
                999_000_000,
                Milliseconds,
            ),
            modified(0, 999_999_999, Nanoseconds),
        ] {
            assert_eq!(accepted.validate(), Ok(()));
        }
        for refused in [
            modified(MIN_CAPTURED_COPY_MODIFIED_UNIX_SECONDS - 1, 0, Seconds),
            modified(MAX_CAPTURED_COPY_MODIFIED_UNIX_SECONDS + 1, 0, Seconds),
            modified(0, 1_000_000_000, Nanoseconds),
            modified(0, 1, Seconds),
            modified(0, 1_000, Milliseconds),
        ] {
            assert_eq!(refused.validate(), Err(Error::ServerModified));
        }
        let captured = |started: u64, completed: u64| CapturedCopyProvenance {
            capture_started_unix_millis: started,
            capture_completed_unix_millis: completed,
            ..sftp()
        };
        assert_eq!(captured(5, 5).validate(), Ok(()));
        assert_eq!(
            captured(0, MAX_CAPTURED_COPY_CAPTURE_UNIX_MILLIS).validate(),
            Ok(())
        );
        // Two wall-clock readings: a clock step may order them either way.
        assert_eq!(captured(6, 5).validate(), Ok(()));
        for (started, completed) in [
            (0, MAX_CAPTURED_COPY_CAPTURE_UNIX_MILLIS + 1),
            (MAX_CAPTURED_COPY_CAPTURE_UNIX_MILLIS + 1, 0),
        ] {
            assert_eq!(
                captured(started, completed).validate(),
                Err(Error::CaptureTime)
            );
        }
        let sized = |size: u64| CapturedCopyProvenance { size, ..sftp() };
        assert_eq!(sized(0).validate(), Ok(()));
        assert_eq!(sized(MAX_CAPTURED_COPY_BYTES).validate(), Ok(()));
        assert_eq!(
            sized(MAX_CAPTURED_COPY_BYTES + 1).validate(),
            Err(Error::Size)
        );
        for digest in [Vec::new(), vec![0; 31], vec![0; 33]] {
            let mut wire = sftp().to_wire().unwrap();
            wire.content_sha256 = digest;
            assert_eq!(
                CapturedCopyProvenance::from_wire(&wire),
                Err(Error::ContentSha256)
            );
        }
    }

    #[test]
    fn checks_and_basis_must_match_the_protocol() {
        use CapturedCopyCheck::{
            AuthenticatedStreamEnd, EndOfFileAtSize, OpenHandleAgreed,
            SizeAndModifiedTimeUnchanged, UniqueFactUnchanged,
        };
        use CapturedCopyProvenanceError as Error;
        let sftp_with =
            |checks: Vec<CapturedCopyCheck>| CapturedCopyProvenance { checks, ..sftp() };
        for refused in [
            Vec::new(),
            vec![SizeAndModifiedTimeUnchanged, OpenHandleAgreed],
            vec![
                OpenHandleAgreed,
                SizeAndModifiedTimeUnchanged,
                EndOfFileAtSize,
            ],
            vec![
                SizeAndModifiedTimeUnchanged,
                OpenHandleAgreed,
                OpenHandleAgreed,
                EndOfFileAtSize,
            ],
            vec![
                SizeAndModifiedTimeUnchanged,
                OpenHandleAgreed,
                EndOfFileAtSize,
                UniqueFactUnchanged,
            ],
        ] {
            assert_eq!(sftp_with(refused).validate(), Err(Error::Checks));
        }
        let ftps_with =
            |checks: Vec<CapturedCopyCheck>| CapturedCopyProvenance { checks, ..ftps() };
        assert_eq!(
            ftps_with(vec![SizeAndModifiedTimeUnchanged, AuthenticatedStreamEnd]).validate(),
            Ok(())
        );
        assert_eq!(
            ftps_with(vec![
                SizeAndModifiedTimeUnchanged,
                EndOfFileAtSize,
                AuthenticatedStreamEnd
            ])
            .validate(),
            Err(Error::Checks)
        );
        assert_eq!(
            ftps_with(vec![SizeAndModifiedTimeUnchanged, UniqueFactUnchanged]).validate(),
            Err(Error::Checks)
        );
        // SFTP v3 states whole seconds in 32 bits and an exact size.
        let mut stream_end = sftp();
        stream_end.length_basis = CapturedCopyLengthBasis::StreamEnd;
        assert_eq!(stream_end.validate(), Err(Error::LengthBasis));
        let mut milliseconds = sftp();
        milliseconds.server_modified.precision = CapturedCopyTimePrecision::Milliseconds;
        assert_eq!(milliseconds.validate(), Err(Error::ServerModified));
        let mut wide = sftp();
        wide.server_modified.unix_seconds = i64::from(u32::MAX) + 1;
        assert_eq!(wide.validate(), Err(Error::ServerModified));
        let mut negative = sftp();
        negative.server_modified.unix_seconds = -1;
        assert_eq!(negative.validate(), Err(Error::ServerModified));
    }

    #[test]
    fn unspecified_or_missing_wire_fields_are_refused_by_name() {
        use CapturedCopyProvenanceError as Error;
        let valid = sftp().to_wire().unwrap();
        let refused = |change: fn(&mut wire::CapturedCopySourceAuthority), expected| {
            let mut wire = valid.clone();
            change(&mut wire);
            assert_eq!(CapturedCopyProvenance::from_wire(&wire), Err(expected));
        };
        refused(|wire| wire.protocol = 0, Error::Protocol);
        refused(|wire| wire.protocol = 99, Error::Protocol);
        refused(|wire| wire.endpoint_display = None, Error::EndpointDisplay);
        refused(|wire| wire.path_display = None, Error::PathDisplay);
        refused(
            |wire| wire.server_modified_unix_seconds = None,
            Error::ServerModified,
        );
        refused(
            |wire| wire.server_modified_precision = 0,
            Error::ServerModified,
        );
        refused(
            |wire| wire.capture_started_unix_millis = None,
            Error::CaptureTime,
        );
        refused(
            |wire| wire.capture_completed_unix_millis = None,
            Error::CaptureTime,
        );
        refused(|wire| wire.checks.push(0), Error::Checks);
        refused(|wire| wire.checks.push(99), Error::Checks);
        refused(|wire| wire.length_basis = 0, Error::LengthBasis);
        assert_eq!(Error::PathDisplay.subject(), "path-display");
        assert_eq!(
            Error::EndpointDisplay.to_string(),
            "invalid captured copy endpoint-display"
        );
    }
}
