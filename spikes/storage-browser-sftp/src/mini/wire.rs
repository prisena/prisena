//! SFTP v3 (draft-ietf-secsh-filexfer-02) wire subset for read-only browsing.
//!
//! Every length, count and string is checked against `Limits` before any
//! allocation that depends on it. Names, handles and paths stay raw bytes;
//! nothing is converted to UTF-8.

use bytes::{BufMut, Bytes, BytesMut};

pub const FXP_INIT: u8 = 1;
pub const FXP_VERSION: u8 = 2;
pub const FXP_OPEN: u8 = 3;
pub const FXP_CLOSE: u8 = 4;
pub const FXP_READ: u8 = 5;
pub const FXP_LSTAT: u8 = 7;
pub const FXP_OPENDIR: u8 = 11;
pub const FXP_READDIR: u8 = 12;
pub const FXP_REALPATH: u8 = 16;
pub const FXP_STATUS: u8 = 101;
pub const FXP_HANDLE: u8 = 102;
pub const FXP_DATA: u8 = 103;
pub const FXP_NAME: u8 = 104;
pub const FXP_ATTRS: u8 = 105;
pub const FXP_EXTENDED: u8 = 200;
pub const FXP_EXTENDED_REPLY: u8 = 201;

pub const FX_OK: u32 = 0;
pub const FX_EOF: u32 = 1;
pub const FX_NO_SUCH_FILE: u32 = 2;
pub const FX_PERMISSION_DENIED: u32 = 3;
pub const FX_FAILURE: u32 = 4;
pub const FX_BAD_MESSAGE: u32 = 5;

pub const ATTR_SIZE: u32 = 0x0000_0001;
pub const ATTR_UIDGID: u32 = 0x0000_0002;
pub const ATTR_PERMISSIONS: u32 = 0x0000_0004;
pub const ATTR_ACMODTIME: u32 = 0x0000_0008;
pub const ATTR_EXTENDED: u32 = 0x8000_0000;
const ATTR_KNOWN: u32 = ATTR_SIZE | ATTR_UIDGID | ATTR_PERMISSIONS | ATTR_ACMODTIME | ATTR_EXTENDED;

/// Minimum encoded size of one NAME entry: filename len + longname len + attr flags.
pub const MIN_NAME_ENTRY: usize = 12;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Largest accepted reply payload (excluding the 4-byte length prefix).
    pub max_packet_len: u32,
    pub max_names_per_reply: u32,
    pub max_name_len: u32,
    pub max_longname_len: u32,
    /// draft-02: handle strings MUST NOT be longer than 256 bytes.
    pub max_handle_len: u32,
    pub max_status_text: u32,
    pub max_version_extensions: u32,
    pub max_extension_bytes: u32,
    pub max_attr_extensions: u32,
    pub max_path_len: u32,
    /// Outstanding requests per channel (all kinds); bounds READDIR read-ahead too.
    pub max_outstanding: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_packet_len: 256 * 1024,
            max_names_per_reply: 1024,
            max_name_len: 1024,
            max_longname_len: 2048,
            max_handle_len: 256,
            max_status_text: 2048,
            max_version_extensions: 32,
            max_extension_bytes: 4096,
            max_attr_extensions: 32,
            max_path_len: 4096,
            max_outstanding: 64,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireError {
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
}

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

/// Checked big-endian reader over one reply payload.
pub struct Rd<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Rd<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Self { b, pos: 0 }
    }
    pub fn remaining(&self) -> usize {
        self.b.len() - self.pos
    }
    pub fn u32(&mut self, what: &'static str) -> Result<u32, WireError> {
        let s = self
            .b
            .get(self.pos..self.pos + 4)
            .ok_or(WireError::Truncated(what))?;
        self.pos += 4;
        Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }
    pub fn u64(&mut self, what: &'static str) -> Result<u64, WireError> {
        let s = self
            .b
            .get(self.pos..self.pos + 8)
            .ok_or(WireError::Truncated(what))?;
        self.pos += 8;
        let mut a = [0u8; 8];
        a.copy_from_slice(s);
        Ok(u64::from_be_bytes(a))
    }
    /// A length-prefixed string, refused when longer than `max` (before use).
    pub fn string(&mut self, what: &'static str, max: u32) -> Result<&'a [u8], WireError> {
        let len = self.u32(what)?;
        if len > max {
            return Err(WireError::TooLong {
                what,
                declared: len as u64,
                limit: max as u64,
            });
        }
        let len = len as usize;
        let s = self
            .b
            .get(self.pos..self.pos + len)
            .ok_or(WireError::Truncated(what))?;
        self.pos += len;
        Ok(s)
    }
    pub fn end(&self, what: &'static str) -> Result<(), WireError> {
        match self.remaining() {
            0 => Ok(()),
            extra => Err(WireError::TrailingBytes { what, extra }),
        }
    }
}

/// Attribute facts exactly as reported; absent fields stay `None` (unknown, not zero).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attrs {
    pub size: Option<u64>,
    pub uid_gid: Option<(u32, u32)>,
    pub permissions: Option<u32>,
    pub atime_mtime: Option<(u32, u32)>,
    pub extended_pairs: u32,
}

pub fn read_attrs(r: &mut Rd<'_>, limits: &Limits) -> Result<Attrs, WireError> {
    let flags = r.u32("attr flags")?;
    if flags & !ATTR_KNOWN != 0 {
        return Err(WireError::UnknownAttrFlags(flags));
    }
    let mut a = Attrs::default();
    if flags & ATTR_SIZE != 0 {
        a.size = Some(r.u64("attr size")?);
    }
    if flags & ATTR_UIDGID != 0 {
        a.uid_gid = Some((r.u32("attr uid")?, r.u32("attr gid")?));
    }
    if flags & ATTR_PERMISSIONS != 0 {
        a.permissions = Some(r.u32("attr permissions")?);
    }
    if flags & ATTR_ACMODTIME != 0 {
        a.atime_mtime = Some((r.u32("attr atime")?, r.u32("attr mtime")?));
    }
    if flags & ATTR_EXTENDED != 0 {
        let n = r.u32("attr extended count")?;
        if n > limits.max_attr_extensions {
            return Err(WireError::TooMany {
                what: "attr extensions",
                declared: n as u64,
                limit: limits.max_attr_extensions as u64,
            });
        }
        for _ in 0..n {
            r.string("attr extended type", limits.max_extension_bytes)?;
            r.string("attr extended data", limits.max_extension_bytes)?;
        }
        a.extended_pairs = n;
    }
    Ok(a)
}

/// One borrowed NAME entry. `longname` is bounded and skipped for framing
/// only; its `ls -l` text is not protocol structure.
pub struct NameEntry<'a> {
    pub filename: &'a [u8],
    pub attrs: Attrs,
}

/// Parse a NAME payload (after type and id) and visit each entry without
/// allocating per entry. The count is checked against both the configured
/// maximum and the bytes actually present before iteration.
pub fn visit_names<'a>(
    payload: &'a [u8],
    limits: &Limits,
    mut visit: impl FnMut(NameEntry<'a>),
) -> Result<u32, WireError> {
    let mut r = Rd::new(payload);
    let count = r.u32("name count")?;
    if count > limits.max_names_per_reply {
        return Err(WireError::TooMany {
            what: "names per reply",
            declared: count as u64,
            limit: limits.max_names_per_reply as u64,
        });
    }
    if (count as u64) * (MIN_NAME_ENTRY as u64) > r.remaining() as u64 {
        return Err(WireError::CountExceedsPayload {
            declared: count as u64,
            remaining: r.remaining() as u64,
        });
    }
    for _ in 0..count {
        let filename = r.string("filename", limits.max_name_len)?;
        r.string("longname", limits.max_longname_len)?;
        let attrs = read_attrs(&mut r, limits)?;
        visit(NameEntry { filename, attrs });
    }
    r.end("name reply")?;
    Ok(count)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub code: u32,
    /// Server text, retained as raw bytes for diagnostics only.
    pub message: Vec<u8>,
}

impl Status {
    pub fn code_name(&self) -> &'static str {
        match self.code {
            FX_OK => "OK",
            FX_EOF => "EOF",
            FX_NO_SUCH_FILE => "NO_SUCH_FILE",
            FX_PERMISSION_DENIED => "PERMISSION_DENIED",
            FX_FAILURE => "FAILURE",
            FX_BAD_MESSAGE => "BAD_MESSAGE",
            6 => "NO_CONNECTION",
            7 => "CONNECTION_LOST",
            8 => "OP_UNSUPPORTED",
            _ => "UNKNOWN",
        }
    }
}

pub fn read_status(payload: &[u8], limits: &Limits) -> Result<Status, WireError> {
    let mut r = Rd::new(payload);
    let code = r.u32("status code")?;
    // draft-02 servers send message and language; tolerate their absence.
    let message = if r.remaining() > 0 {
        let m = r.string("status message", limits.max_status_text)?.to_vec();
        if r.remaining() > 0 {
            r.string("status language", limits.max_status_text)?;
        }
        m
    } else {
        Vec::new()
    };
    r.end("status")?;
    Ok(Status { code, message })
}

// ---- request encoding ------------------------------------------------------

pub struct Req(BytesMut);

impl Req {
    pub fn new(kind: u8) -> Self {
        let mut b = BytesMut::with_capacity(64);
        b.put_u32(0); // length placeholder
        b.put_u8(kind);
        Self(b)
    }
    pub fn u32(mut self, v: u32) -> Self {
        self.0.put_u32(v);
        self
    }
    pub fn u64(mut self, v: u64) -> Self {
        self.0.put_u64(v);
        self
    }
    pub fn string(mut self, s: &[u8]) -> Self {
        self.0.put_u32(s.len() as u32);
        self.0.put_slice(s);
        self
    }
    pub fn finish(mut self) -> Bytes {
        let len = (self.0.len() - 4) as u32;
        self.0[0..4].copy_from_slice(&len.to_be_bytes());
        self.0.freeze()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name_payload(entries: &[(&[u8], u32)]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&(entries.len() as u32).to_be_bytes());
        for (name, flags) in entries {
            v.extend_from_slice(&(name.len() as u32).to_be_bytes());
            v.extend_from_slice(name);
            v.extend_from_slice(&0u32.to_be_bytes()); // empty longname
            v.extend_from_slice(&flags.to_be_bytes());
            if flags & ATTR_SIZE != 0 {
                v.extend_from_slice(&7u64.to_be_bytes());
            }
        }
        v
    }

    #[test]
    fn non_utf8_names_stay_raw_and_distinct() {
        let p = name_payload(&[(b"\xff", 0), (b"\xfe", 0), (b"caf\xe9", ATTR_SIZE)]);
        let mut seen = Vec::new();
        let n = visit_names(&p, &Limits::default(), |e| {
            seen.push((e.filename.to_vec(), e.attrs))
        })
        .unwrap();
        assert_eq!(n, 3);
        assert_eq!(seen[0].0, b"\xff");
        assert_eq!(seen[1].0, b"\xfe");
        assert_ne!(seen[0].0, seen[1].0);
        assert_eq!(seen[2].1.size, Some(7));
        assert_eq!(seen[0].1.size, None, "absent size is unknown, not zero");
    }

    #[test]
    fn huge_count_is_refused_before_iteration() {
        let mut p = Vec::new();
        p.extend_from_slice(&0xFFFF_FFF0u32.to_be_bytes());
        p.extend_from_slice(&[0u8; 24]);
        let err = visit_names(&p, &Limits::default(), |_| unreachable!()).unwrap_err();
        assert!(matches!(err, WireError::TooMany { .. }), "{err:?}");
        let limits = Limits {
            max_names_per_reply: u32::MAX,
            ..Limits::default()
        };
        let err = visit_names(&p, &limits, |_| unreachable!()).unwrap_err();
        assert!(
            matches!(err, WireError::CountExceedsPayload { .. }),
            "{err:?}"
        );
    }

    #[test]
    fn oversize_name_is_refused_not_truncated() {
        let long = vec![b'a'; 2000];
        let p = name_payload(&[(&long, 0)]);
        let err = visit_names(&p, &Limits::default(), |_| unreachable!()).unwrap_err();
        assert_eq!(
            err,
            WireError::TooLong {
                what: "filename",
                declared: 2000,
                limit: 1024
            }
        );
    }

    #[test]
    fn unknown_attr_flags_and_trailing_bytes_are_errors() {
        let p = name_payload(&[(b"x", 0x10)]);
        assert!(matches!(
            visit_names(&p, &Limits::default(), |_| {}).unwrap_err(),
            WireError::UnknownAttrFlags(0x10)
        ));
        let mut p = name_payload(&[(b"x", 0)]);
        p.push(0);
        assert!(matches!(
            visit_names(&p, &Limits::default(), |_| {}).unwrap_err(),
            WireError::TrailingBytes { .. }
        ));
    }

    #[test]
    fn extended_attrs_are_consumed_within_bounds() {
        let mut p = Vec::new();
        p.extend_from_slice(&1u32.to_be_bytes());
        p.extend_from_slice(&1u32.to_be_bytes());
        p.push(b'x');
        p.extend_from_slice(&0u32.to_be_bytes());
        p.extend_from_slice(&ATTR_EXTENDED.to_be_bytes());
        p.extend_from_slice(&1u32.to_be_bytes());
        for s in [&b"t@example"[..], &b"v"[..]] {
            p.extend_from_slice(&(s.len() as u32).to_be_bytes());
            p.extend_from_slice(s);
        }
        let mut pairs = 0;
        visit_names(&p, &Limits::default(), |e| pairs = e.attrs.extended_pairs).unwrap();
        assert_eq!(pairs, 1);
    }

    #[test]
    fn status_without_text_is_accepted() {
        let s = read_status(&FX_EOF.to_be_bytes(), &Limits::default()).unwrap();
        assert_eq!(s.code, FX_EOF);
        assert!(s.message.is_empty());
    }
}
