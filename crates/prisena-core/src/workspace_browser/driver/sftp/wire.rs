//! Bounded SFTP v3 subset (draft-ietf-secsh-filexfer-02, as OpenSSH
//! implements it): the browse requests INIT/VERSION, OPENDIR, READDIR, CLOSE,
//! LSTAT and REALPATH, and the captured-copy reads (WP12, ADR-0242) OPEN with
//! `SSH_FXF_READ` only, READ, FSTAT and the `limits@openssh.com` EXTENDED
//! request. No request that writes, renames, removes or sets attributes is
//! encoded.
//!
//! Every length, count and string is checked against [`ProtocolLimits`] or
//! the bytes actually present before it is used; nothing is reserved from a
//! peer-declared size. A DATA payload's declared length is checked against
//! the length its READ asked for before any byte of it is used. Names,
//! handles and paths stay raw bytes; nothing is converted to UTF-8. Request
//! encoding takes only caller-bounded inputs.

use super::super::super::contract::{BrowserFailure, ProtocolInputLimits};
use super::super::super::wire::{BrowserErrorCode, BrowserLimitReason};

pub(super) const FXP_INIT: u8 = 1;
pub(super) const FXP_VERSION: u8 = 2;
pub(super) const FXP_OPEN: u8 = 3;
pub(super) const FXP_CLOSE: u8 = 4;
pub(super) const FXP_READ: u8 = 5;
pub(crate) const FXP_LSTAT: u8 = 7;
pub(super) const FXP_FSTAT: u8 = 8;
pub(super) const FXP_OPENDIR: u8 = 11;
pub(super) const FXP_READDIR: u8 = 12;
pub(super) const FXP_REALPATH: u8 = 16;
pub(super) const FXP_STATUS: u8 = 101;
pub(super) const FXP_HANDLE: u8 = 102;
pub(super) const FXP_DATA: u8 = 103;
pub(super) const FXP_NAME: u8 = 104;
pub(super) const FXP_ATTRS: u8 = 105;
pub(super) const FXP_EXTENDED: u8 = 200;
pub(super) const FXP_EXTENDED_REPLY: u8 = 201;

/// `SSH_FXF_READ`: the only OPEN flag this client sends. No create,
/// truncate, append or write flag is ever encoded.
pub(super) const FXF_READ: u32 = 0x0000_0001;

/// OpenSSH's server limits extension (PROTOCOL §4.8), advertised in VERSION.
pub(super) const LIMITS_EXTENSION: &[u8] = b"limits@openssh.com";

/// The bytes of a DATA reply frame around its data: the 4-byte length, the
/// type, the request id and the data string's length.
pub(super) const DATA_FRAME_OVERHEAD: u64 = 4 + 1 + 4 + 4;

/// The only protocol version this client speaks.
pub(super) const SFTP_VERSION: u32 = 3;

pub(super) const FX_OK: u32 = 0;
pub(super) const FX_EOF: u32 = 1;
pub(super) const FX_NO_SUCH_FILE: u32 = 2;
pub(super) const FX_PERMISSION_DENIED: u32 = 3;
pub(super) const FX_FAILURE: u32 = 4;
pub(super) const FX_BAD_MESSAGE: u32 = 5;
pub(super) const FX_NO_CONNECTION: u32 = 6;
pub(super) const FX_CONNECTION_LOST: u32 = 7;
pub(super) const FX_OP_UNSUPPORTED: u32 = 8;

pub(super) const ATTR_SIZE: u32 = 0x0000_0001;
pub(super) const ATTR_UIDGID: u32 = 0x0000_0002;
pub(super) const ATTR_PERMISSIONS: u32 = 0x0000_0004;
pub(super) const ATTR_ACMODTIME: u32 = 0x0000_0008;
pub(super) const ATTR_EXTENDED: u32 = 0x8000_0000;
const ATTR_KNOWN: u32 = ATTR_SIZE | ATTR_UIDGID | ATTR_PERMISSIONS | ATTR_ACMODTIME | ATTR_EXTENDED;

/// POSIX file-type bits carried in the v3 `permissions` attribute.
pub(super) const S_IFMT: u32 = 0o170_000;
pub(crate) const S_IFDIR: u32 = 0o040_000;
pub(crate) const S_IFREG: u32 = 0o100_000;
pub(super) const S_IFLNK: u32 = 0o120_000;

/// Smallest encoded NAME entry: filename length, longname length, attr flags.
pub(super) const MIN_NAME_ENTRY: u64 = 12;

/// Per-channel protocol bounds. These are prototype measurements (WP10a-0,
/// WP10a), not BrowserPolicy values: `within` narrows them to D8's protocol
/// input limits, and never widens them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ProtocolLimits {
    /// Largest accepted reply: type byte plus payload, excluding the 4-byte
    /// length (OpenSSH `limits@openssh.com` reports 262,144).
    pub max_packet: u32,
    /// NAME entries in one reply; also checked against the bytes present.
    pub max_names_per_reply: u32,
    /// draft-02: handle strings MUST NOT be longer than 256 bytes.
    pub max_handle: u32,
    pub max_status_text: u32,
    pub max_version_extensions: u32,
    pub max_extension_bytes: u32,
    pub max_attr_extensions: u32,
    /// Largest request path this client encodes.
    pub max_path: u32,
    /// Requests of every kind outstanding on one channel.
    pub max_outstanding: u32,
    /// READDIR/LSTAT read-ahead depth. With `max_packet` it bounds the reply
    /// bytes one channel can have in flight (russh R2/R3 mitigation).
    pub readahead: u32,
}

impl ProtocolLimits {
    pub(crate) const PROTOTYPE: Self = Self {
        max_packet: 256 * 1024,
        max_names_per_reply: 1024,
        max_handle: 256,
        max_status_text: 2048,
        max_version_extensions: 32,
        max_extension_bytes: 4096,
        max_attr_extensions: 32,
        max_path: 4096,
        max_outstanding: 64,
        readahead: 4,
    };

    /// Internal coherence: read-ahead leaves room for one CLOSE, and every
    /// bound admits at least the smallest legal message.
    pub(crate) fn validate(&self) -> Result<(), BrowserFailure> {
        let coherent = self.max_packet >= 4 * 1024
            && self.max_names_per_reply >= 1
            && self.max_handle >= 4
            && self.max_handle <= 256
            && self.max_path >= 2
            && self.readahead >= 1
            && self.max_outstanding > self.readahead;
        if coherent {
            Ok(())
        } else {
            Err(limit(BrowserLimitReason::ProtocolInput))
        }
    }

    /// Narrow to D8's protocol input policy: packet, collection and
    /// read-ahead bounds only ever shrink. An unusable result is refused.
    pub(crate) fn within(self, policy: &ProtocolInputLimits) -> Result<Self, BrowserFailure> {
        let narrow = |current: u32, bound: usize| -> u32 {
            u32::try_from(bound).map_or(current, |bound| current.min(bound))
        };
        let mut limits = self;
        limits.max_packet = narrow(limits.max_packet, policy.packet_bytes);
        limits.max_names_per_reply = narrow(limits.max_names_per_reply, policy.collection_items);
        limits.readahead = narrow(limits.readahead, policy.read_ahead.count);
        let per_reply = u64::from(limits.max_packet) + 4;
        let byte_depth = u64::try_from(policy.read_ahead.bytes).unwrap_or(u64::MAX) / per_reply;
        limits.readahead = limits
            .readahead
            .min(u32::try_from(byte_depth).unwrap_or(u32::MAX));
        limits.validate()?;
        Ok(limits)
    }

    /// Reply bytes one channel can have outstanding at read-ahead depth.
    pub(crate) fn inflight_reply_bytes(&self) -> u64 {
        u64::from(self.readahead) * (u64::from(self.max_packet) + 4)
    }
}

fn limit(reason: BrowserLimitReason) -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code: BrowserErrorCode::Limit,
        limiting_axis: Some(reason),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum WireError {
    Truncated(&'static str),
    TooLong {
        what: &'static str,
        declared: u64,
        limit: u64,
    },
    TooMany {
        what: &'static str,
        declared: u64,
        limit: u64,
    },
    CountExceedsPayload {
        declared: u64,
        remaining: u64,
    },
    UnknownAttrFlags(u32),
    TrailingBytes {
        what: &'static str,
        extra: usize,
    },
    UnexpectedType {
        expected: &'static str,
        got: u8,
    },
    Version(u32),
}

/// Checked big-endian reader over one reply payload.
pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    pub(super) fn remaining(&self) -> usize {
        self.bytes.len() - self.position
    }

    fn take(&mut self, length: usize, what: &'static str) -> Result<&'a [u8], WireError> {
        let end = self
            .position
            .checked_add(length)
            .ok_or(WireError::Truncated(what))?;
        let slice = self
            .bytes
            .get(self.position..end)
            .ok_or(WireError::Truncated(what))?;
        self.position = end;
        Ok(slice)
    }

    pub(super) fn u32(&mut self, what: &'static str) -> Result<u32, WireError> {
        let bytes = self.take(4, what)?;
        Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub(super) fn u64(&mut self, what: &'static str) -> Result<u64, WireError> {
        let high = self.u32(what)?;
        let low = self.u32(what)?;
        Ok((u64::from(high) << 32) | u64::from(low))
    }

    /// A length-prefixed string refused when longer than `max`, before use.
    pub(super) fn string(&mut self, what: &'static str, max: u32) -> Result<&'a [u8], WireError> {
        let length = self.u32(what)?;
        if length > max {
            return Err(WireError::TooLong {
                what,
                declared: u64::from(length),
                limit: u64::from(max),
            });
        }
        self.take(length as usize, what)
    }

    /// A length-prefixed string bounded only by the (already bounded) reply
    /// it sits in: the declared length must fit in the bytes present.
    pub(super) fn framed(&mut self, what: &'static str) -> Result<&'a [u8], WireError> {
        let length = self.u32(what)?;
        if u64::from(length) > self.remaining() as u64 {
            return Err(WireError::Truncated(what));
        }
        self.take(length as usize, what)
    }

    pub(super) fn end(&self, what: &'static str) -> Result<(), WireError> {
        match self.remaining() {
            0 => Ok(()),
            extra => Err(WireError::TrailingBytes { what, extra }),
        }
    }
}

/// Attribute facts exactly as reported; absent fields stay `None`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Attrs {
    pub size: Option<u64>,
    pub permissions: Option<u32>,
    pub mtime: Option<u32>,
    pub extended_pairs: u32,
}

pub(super) fn read_attrs(
    reader: &mut Reader<'_>,
    limits: &ProtocolLimits,
) -> Result<Attrs, WireError> {
    let flags = reader.u32("attr flags")?;
    if flags & !ATTR_KNOWN != 0 {
        return Err(WireError::UnknownAttrFlags(flags));
    }
    let mut attrs = Attrs::default();
    if flags & ATTR_SIZE != 0 {
        attrs.size = Some(reader.u64("attr size")?);
    }
    if flags & ATTR_UIDGID != 0 {
        reader.u32("attr uid")?;
        reader.u32("attr gid")?;
    }
    if flags & ATTR_PERMISSIONS != 0 {
        attrs.permissions = Some(reader.u32("attr permissions")?);
    }
    if flags & ATTR_ACMODTIME != 0 {
        reader.u32("attr atime")?;
        attrs.mtime = Some(reader.u32("attr mtime")?);
    }
    if flags & ATTR_EXTENDED != 0 {
        let count = reader.u32("attr extended count")?;
        if count > limits.max_attr_extensions {
            return Err(WireError::TooMany {
                what: "attr extensions",
                declared: u64::from(count),
                limit: u64::from(limits.max_attr_extensions),
            });
        }
        for _ in 0..count {
            reader.string("attr extended type", limits.max_extension_bytes)?;
            reader.string("attr extended data", limits.max_extension_bytes)?;
        }
        attrs.extended_pairs = count;
    }
    Ok(attrs)
}

/// One borrowed NAME entry. `longname` is consumed for framing only: its
/// `ls -l` text is not protocol structure and is never interpreted.
pub(super) struct NameEntry<'a> {
    pub filename: &'a [u8],
    pub attrs: Attrs,
}

/// Visit each entry of a NAME payload (after the request id) without
/// allocating per entry. The count is checked against the configured maximum
/// and the bytes actually present before iteration.
pub(super) fn visit_names<'a>(
    payload: &'a [u8],
    limits: &ProtocolLimits,
    mut visit: impl FnMut(NameEntry<'a>),
) -> Result<u32, WireError> {
    let mut reader = Reader::new(payload);
    let count = reader.u32("name count")?;
    if count > limits.max_names_per_reply {
        return Err(WireError::TooMany {
            what: "names per reply",
            declared: u64::from(count),
            limit: u64::from(limits.max_names_per_reply),
        });
    }
    if u64::from(count) * MIN_NAME_ENTRY > reader.remaining() as u64 {
        return Err(WireError::CountExceedsPayload {
            declared: u64::from(count),
            remaining: reader.remaining() as u64,
        });
    }
    for _ in 0..count {
        let filename = reader.framed("filename")?;
        reader.framed("longname")?;
        let attrs = read_attrs(&mut reader, limits)?;
        visit(NameEntry { filename, attrs });
    }
    reader.end("name reply")?;
    Ok(count)
}

/// A REALPATH reply carries exactly one name; its path is bounded by
/// `max_path`, never truncated.
pub(super) fn single_name(payload: &[u8], limits: &ProtocolLimits) -> Result<Vec<u8>, WireError> {
    let mut path = None;
    let count = visit_names(payload, limits, |entry| path = Some(entry.filename))?;
    match (count, path) {
        (1, Some(path)) if path.len() <= limits.max_path as usize => Ok(path.to_vec()),
        (1, Some(path)) => Err(WireError::TooLong {
            what: "realpath name",
            declared: path.len() as u64,
            limit: u64::from(limits.max_path),
        }),
        (declared, _) => Err(WireError::TooMany {
            what: "realpath names",
            declared: u64::from(declared),
            limit: 1,
        }),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Status {
    pub code: u32,
    /// Bounded server text, kept only for local diagnostics; it never reaches
    /// a BrowserIssue (sanitized categories only).
    pub message_bytes: usize,
}

pub(super) fn read_status(payload: &[u8], limits: &ProtocolLimits) -> Result<Status, WireError> {
    let mut reader = Reader::new(payload);
    let code = reader.u32("status code")?;
    // draft-02 servers send message and language tag; tolerate their absence.
    let mut message_bytes = 0;
    if reader.remaining() > 0 {
        message_bytes = reader
            .string("status message", limits.max_status_text)?
            .len();
        if reader.remaining() > 0 {
            reader.string("status language", limits.max_status_text)?;
        }
    }
    reader.end("status")?;
    Ok(Status {
        code,
        message_bytes,
    })
}

pub(super) fn read_handle<'a>(
    payload: &'a [u8],
    limits: &ProtocolLimits,
) -> Result<&'a [u8], WireError> {
    let mut reader = Reader::new(payload);
    let handle = reader.string("handle", limits.max_handle)?;
    reader.end("handle")?;
    Ok(handle)
}

pub(super) fn read_attrs_reply(
    payload: &[u8],
    limits: &ProtocolLimits,
) -> Result<Attrs, WireError> {
    let mut reader = Reader::new(payload);
    let attrs = read_attrs(&mut reader, limits)?;
    reader.end("attrs")?;
    Ok(attrs)
}

/// A DATA payload (after the request id): exactly one data string. Its
/// declared length is refused when it exceeds `requested`, the length the
/// READ asked for, before any byte is used; the returned slice borrows the
/// (already bounded) reply and allocates nothing.
pub(super) fn read_data(payload: &[u8], requested: u32) -> Result<&[u8], WireError> {
    let mut reader = Reader::new(payload);
    let data = reader.string("data", requested)?;
    reader.end("data")?;
    Ok(data)
}

/// The `limits@openssh.com` reply (OpenSSH PROTOCOL §4.8). Zero means the
/// server states no limit for that field.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ServerLimits {
    pub max_packet_length: u64,
    pub max_read_length: u64,
    pub max_write_length: u64,
    pub max_open_handles: u64,
}

/// An EXTENDED_REPLY payload (after the request id) to `limits@openssh.com`:
/// exactly four uint64 values.
pub(super) fn read_server_limits(payload: &[u8]) -> Result<ServerLimits, WireError> {
    let mut reader = Reader::new(payload);
    let limits = ServerLimits {
        max_packet_length: reader.u64("max packet length")?,
        max_read_length: reader.u64("max read length")?,
        max_write_length: reader.u64("max write length")?,
        max_open_handles: reader.u64("max open handles")?,
    };
    reader.end("limits reply")?;
    Ok(limits)
}

/// VERSION payload: the server version followed by bounded extension pairs.
/// Only extension names are kept, for diagnostics.
pub(super) fn read_version(
    payload: &[u8],
    limits: &ProtocolLimits,
) -> Result<Vec<Vec<u8>>, WireError> {
    let mut reader = Reader::new(payload);
    let version = reader.u32("version")?;
    let mut names = Vec::new();
    while reader.remaining() > 0 {
        if names.len() as u64 >= u64::from(limits.max_version_extensions) {
            return Err(WireError::TooMany {
                what: "version extensions",
                declared: names.len() as u64 + 1,
                limit: u64::from(limits.max_version_extensions),
            });
        }
        let name = reader.string("extension name", limits.max_extension_bytes)?;
        reader.string("extension data", limits.max_extension_bytes)?;
        names.push(name.to_vec());
    }
    if version != SFTP_VERSION {
        return Err(WireError::Version(version));
    }
    Ok(names)
}

/// Encoder for one request frame (4-byte length, type, then fields).
pub(super) struct Request(Vec<u8>);

impl Request {
    pub(super) fn new(kind: u8) -> Self {
        let mut buffer = Vec::with_capacity(64);
        buffer.extend_from_slice(&[0, 0, 0, 0, kind]);
        Self(buffer)
    }

    pub(super) fn u32(mut self, value: u32) -> Self {
        self.0.extend_from_slice(&value.to_be_bytes());
        self
    }

    pub(super) fn u64(mut self, value: u64) -> Self {
        self.0.extend_from_slice(&value.to_be_bytes());
        self
    }

    /// The caller has already bounded `bytes` (path/handle limits), so the
    /// length always fits a u32 here.
    pub(super) fn string(mut self, bytes: &[u8]) -> Self {
        let length = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
        self.0.extend_from_slice(&length.to_be_bytes());
        self.0.extend_from_slice(bytes);
        self
    }

    pub(super) fn finish(mut self) -> Vec<u8> {
        let length = u32::try_from(self.0.len() - 4).unwrap_or(u32::MAX);
        self.0[0..4].copy_from_slice(&length.to_be_bytes());
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_browser::contract::CountAndBytes;

    fn limits() -> ProtocolLimits {
        ProtocolLimits::PROTOTYPE
    }

    fn name_payload(entries: &[(&[u8], u32)]) -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(&(entries.len() as u32).to_be_bytes());
        for (name, flags) in entries {
            payload.extend_from_slice(&(name.len() as u32).to_be_bytes());
            payload.extend_from_slice(name);
            payload.extend_from_slice(&0u32.to_be_bytes());
            payload.extend_from_slice(&flags.to_be_bytes());
            if flags & ATTR_SIZE != 0 {
                payload.extend_from_slice(&7u64.to_be_bytes());
            }
            if flags & ATTR_PERMISSIONS != 0 {
                payload.extend_from_slice(&(S_IFREG | 0o644).to_be_bytes());
            }
        }
        payload
    }

    #[test]
    fn non_utf8_names_stay_raw_distinct_and_absent_facts_stay_unknown() {
        let payload = name_payload(&[
            (b"\xff", 0),
            (b"\xfe", 0),
            (b"caf\xe9", ATTR_SIZE | ATTR_PERMISSIONS),
        ]);
        let mut seen = Vec::new();
        let count = visit_names(&payload, &limits(), |entry| {
            seen.push((entry.filename.to_vec(), entry.attrs))
        })
        .unwrap();
        assert_eq!(count, 3);
        assert_eq!(seen[0].0, b"\xff");
        assert_eq!(seen[1].0, b"\xfe");
        assert_eq!(seen[2].1.size, Some(7));
        assert_eq!(seen[2].1.permissions, Some(S_IFREG | 0o644));
        assert_eq!(seen[0].1.size, None, "absent size is unknown, not zero");
        assert_eq!(seen[0].1.mtime, None);
    }

    #[test]
    fn a_huge_declared_name_count_is_refused_before_iteration() {
        let mut payload = Vec::new();
        payload.extend_from_slice(&0xFFFF_FFF0u32.to_be_bytes());
        payload.extend_from_slice(&[0u8; 24]);
        let error =
            visit_names(&payload, &limits(), |_| panic!("no entry is visited")).unwrap_err();
        assert!(matches!(error, WireError::TooMany { .. }), "{error:?}");
        let wide = ProtocolLimits {
            max_names_per_reply: u32::MAX,
            ..limits()
        };
        let error = visit_names(&payload, &wide, |_| panic!("no entry is visited")).unwrap_err();
        assert!(
            matches!(
                error,
                WireError::CountExceedsPayload {
                    declared: 0xFFFF_FFF0,
                    ..
                }
            ),
            "the count is checked against the bytes present: {error:?}"
        );
    }

    #[test]
    fn a_declared_string_longer_than_its_reply_is_truncation_not_allocation() {
        let mut payload = Vec::new();
        payload.extend_from_slice(&1u32.to_be_bytes());
        payload.extend_from_slice(&0x7FFF_FFFFu32.to_be_bytes());
        payload.extend_from_slice(&[0u8; 16]);
        assert_eq!(
            visit_names(&payload, &limits(), |_| {}).unwrap_err(),
            WireError::Truncated("filename")
        );
        let handle = [0xFF, 0xFF, 0xFF, 0xFF];
        assert!(matches!(
            read_handle(&handle, &limits()).unwrap_err(),
            WireError::TooLong { what: "handle", .. }
        ));
    }

    #[test]
    fn unknown_attr_flags_and_trailing_bytes_are_errors() {
        let payload = name_payload(&[(b"x", 0x10)]);
        assert_eq!(
            visit_names(&payload, &limits(), |_| {}).unwrap_err(),
            WireError::UnknownAttrFlags(0x10)
        );
        let mut payload = name_payload(&[(b"x", 0)]);
        payload.push(0);
        assert!(matches!(
            visit_names(&payload, &limits(), |_| {}).unwrap_err(),
            WireError::TrailingBytes { .. }
        ));
    }

    #[test]
    fn extended_attrs_are_consumed_within_bounds() {
        let mut payload = Vec::new();
        payload.extend_from_slice(&1u32.to_be_bytes());
        payload.extend_from_slice(&1u32.to_be_bytes());
        payload.push(b'x');
        payload.extend_from_slice(&0u32.to_be_bytes());
        payload.extend_from_slice(&ATTR_EXTENDED.to_be_bytes());
        payload.extend_from_slice(&1u32.to_be_bytes());
        for field in [&b"t@example"[..], &b"v"[..]] {
            payload.extend_from_slice(&(field.len() as u32).to_be_bytes());
            payload.extend_from_slice(field);
        }
        let mut pairs = 0;
        visit_names(&payload, &limits(), |entry| {
            pairs = entry.attrs.extended_pairs
        })
        .unwrap();
        assert_eq!(pairs, 1);
        let mut many = Vec::new();
        many.extend_from_slice(&ATTR_EXTENDED.to_be_bytes());
        many.extend_from_slice(&1_000u32.to_be_bytes());
        assert!(matches!(
            read_attrs_reply(&many, &limits()).unwrap_err(),
            WireError::TooMany {
                what: "attr extensions",
                ..
            }
        ));
    }

    #[test]
    fn status_without_text_is_accepted_and_oversized_text_refused() {
        let status = read_status(&FX_EOF.to_be_bytes(), &limits()).unwrap();
        assert_eq!(status.code, FX_EOF);
        assert_eq!(status.message_bytes, 0);
        let mut long = FX_FAILURE.to_be_bytes().to_vec();
        long.extend_from_slice(&100_000u32.to_be_bytes());
        assert!(matches!(
            read_status(&long, &limits()).unwrap_err(),
            WireError::TooLong {
                what: "status message",
                ..
            }
        ));
    }

    #[test]
    fn version_must_be_three_with_bounded_extensions() {
        let mut payload = 3u32.to_be_bytes().to_vec();
        for name in [&b"limits@openssh.com"[..], &b"posix-rename@openssh.com"[..]] {
            payload.extend_from_slice(&(name.len() as u32).to_be_bytes());
            payload.extend_from_slice(name);
            payload.extend_from_slice(&1u32.to_be_bytes());
            payload.push(b'1');
        }
        assert_eq!(read_version(&payload, &limits()).unwrap().len(), 2);
        assert_eq!(
            read_version(&6u32.to_be_bytes(), &limits()).unwrap_err(),
            WireError::Version(6)
        );
        let few = ProtocolLimits {
            max_version_extensions: 1,
            ..limits()
        };
        assert!(matches!(
            read_version(&payload, &few).unwrap_err(),
            WireError::TooMany { .. }
        ));
    }

    #[test]
    fn realpath_needs_exactly_one_bounded_name() {
        assert_eq!(
            single_name(&name_payload(&[(b"/home/browse", 0)]), &limits()).unwrap(),
            b"/home/browse".to_vec()
        );
        assert!(single_name(&name_payload(&[(b"a", 0), (b"b", 0)]), &limits()).is_err());
        let long = vec![b'p'; 5000];
        assert!(single_name(&name_payload(&[(&long, 0)]), &limits()).is_err());
    }

    #[test]
    fn requests_encode_their_exact_length() {
        let frame = Request::new(FXP_READDIR)
            .u32(9)
            .string(b"\xff\xfe\x80\x00")
            .finish();
        assert_eq!(&frame[0..4], &13u32.to_be_bytes());
        assert_eq!(frame[4], FXP_READDIR);
        assert_eq!(&frame[5..9], &9u32.to_be_bytes());
        assert_eq!(&frame[13..], b"\xff\xfe\x80\x00");
    }

    #[test]
    fn a_read_request_carries_its_offset_and_length_after_the_handle() {
        let frame = Request::new(FXP_READ)
            .u32(3)
            .string(b"\x00\x01")
            .u64(0x0000_0001_0000_0002)
            .u32(32 * 1024)
            .finish();
        assert_eq!(&frame[0..4], &(1u32 + 4 + 4 + 2 + 8 + 4).to_be_bytes());
        assert_eq!(frame[4], FXP_READ);
        assert_eq!(&frame[9..13], &2u32.to_be_bytes());
        assert_eq!(&frame[15..23], &0x0000_0001_0000_0002u64.to_be_bytes());
        assert_eq!(&frame[23..27], &(32u32 * 1024).to_be_bytes());
    }

    #[test]
    fn data_is_bounded_by_the_length_its_read_asked_for() {
        let mut payload = 5u32.to_be_bytes().to_vec();
        payload.extend_from_slice(b"hello");
        assert_eq!(read_data(&payload, 5).unwrap(), b"hello");
        assert_eq!(read_data(&payload, 1024).unwrap(), b"hello");
        // More data than asked for is refused at its length header.
        assert!(matches!(
            read_data(&payload, 4).unwrap_err(),
            WireError::TooLong {
                what: "data",
                declared: 5,
                limit: 4
            }
        ));
        // A declared length the reply does not hold is truncation.
        let mut short = 1024u32.to_be_bytes().to_vec();
        short.extend_from_slice(b"abc");
        assert_eq!(
            read_data(&short, 4096).unwrap_err(),
            WireError::Truncated("data")
        );
        payload.push(0);
        assert!(matches!(
            read_data(&payload, 5).unwrap_err(),
            WireError::TrailingBytes { what: "data", .. }
        ));
        assert_eq!(read_data(&0u32.to_be_bytes(), 1).unwrap(), b"");
    }

    #[test]
    fn the_limits_reply_is_exactly_four_numbers() {
        let mut payload = Vec::new();
        for value in [256 * 1024u64, 261_120, 261_120, 0] {
            payload.extend_from_slice(&value.to_be_bytes());
        }
        assert_eq!(
            read_server_limits(&payload).unwrap(),
            ServerLimits {
                max_packet_length: 256 * 1024,
                max_read_length: 261_120,
                max_write_length: 261_120,
                max_open_handles: 0,
            }
        );
        assert!(read_server_limits(&payload[..31]).is_err());
        payload.push(1);
        assert!(matches!(
            read_server_limits(&payload).unwrap_err(),
            WireError::TrailingBytes { .. }
        ));
    }

    #[test]
    fn policy_only_narrows_and_refuses_unusable_limits() {
        let policy = ProtocolInputLimits {
            body_bytes: 1 << 20,
            packet_bytes: 64 * 1024,
            line_bytes: 1024,
            collection_items: 200,
            decoded_bytes: 1 << 20,
            native_continuation_bytes: 0,
            read_ahead: CountAndBytes {
                count: 16,
                bytes: 2 * (64 * 1024 + 4),
            },
        };
        let narrowed = ProtocolLimits::PROTOTYPE.within(&policy).unwrap();
        assert_eq!(narrowed.max_packet, 64 * 1024);
        assert_eq!(narrowed.max_names_per_reply, 200);
        assert_eq!(narrowed.readahead, 2, "read-ahead bytes bound the depth");
        let wide = ProtocolInputLimits {
            packet_bytes: 1 << 30,
            collection_items: 1 << 20,
            read_ahead: CountAndBytes {
                count: 1 << 20,
                bytes: 1 << 40,
            },
            ..policy
        };
        assert_eq!(
            ProtocolLimits::PROTOTYPE.within(&wide).unwrap(),
            ProtocolLimits::PROTOTYPE,
            "policy never widens a prototype bound"
        );
        let unusable = ProtocolInputLimits {
            packet_bytes: 512,
            ..policy
        };
        assert!(ProtocolLimits::PROTOTYPE.within(&unusable).is_err());
        assert_eq!(
            ProtocolLimits::PROTOTYPE.inflight_reply_bytes(),
            4 * (256 * 1024 + 4)
        );
    }
}
