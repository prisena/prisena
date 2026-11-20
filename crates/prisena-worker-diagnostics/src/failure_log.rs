//! Bounded Worker Log records on FD 204. FD 202's performance protocol is separate.

use std::fmt;
use std::io::Write as _;
use std::panic::Location;

use prisena_format_plugin_contract::grpc::valid_wire_id;

/// At most the POSIX minimum atomic pipe write size, including the newline.
pub const MAX_FRAME_BYTES: usize = 512;
pub const READY: &[u8; 6] = b"ready\n";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FailureOrigin<'a> {
    file: &'a str,
    line: u32,
    column: u32,
}

impl<'a> FailureOrigin<'a> {
    pub fn from_location(location: &'a Location<'_>) -> Option<Self> {
        Self::new(location.file(), location.line(), location.column())
    }

    pub fn new(file: &'a str, line: u32, column: u32) -> Option<Self> {
        // Reserve space for two u32 decimal numbers and the two separators.
        if file.len() > 138
            || !(file.starts_with("crates/") || file.starts_with("plugins/formats/"))
            || !file.ends_with(".rs")
            || file.split('/').any(|part| !safe_token(part))
            || line == 0
            || column == 0
        {
            return None;
        }
        Some(Self { file, line, column })
    }
}

impl fmt::Display for FailureOrigin<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}:{}", self.file, self.line, self.column)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FailureScope<'a> {
    Job(&'a str),
    Projection(&'a str),
    Worker,
}

impl<'a> FailureScope<'a> {
    fn from_fields(kind: &str, reference: &'a str) -> Option<Self> {
        match (kind, reference) {
            ("j", job) => Some(Self::Job(job)),
            ("p", session) => Some(Self::Projection(session)),
            ("w", "") => Some(Self::Worker),
            _ => None,
        }
    }

    fn fields(self) -> (&'static str, &'a str) {
        match self {
            Self::Job(job) => ("j", job),
            Self::Projection(session) => ("p", session),
            Self::Worker => ("w", ""),
        }
    }

    fn valid_callback(self, operation: &str) -> bool {
        valid_wire_id(operation, 128)
            && match self {
                Self::Job(job) => {
                    job.strip_prefix("job-")
                        .is_some_and(|id| id.parse::<u64>().is_ok())
                        && valid_wire_id(job, 24)
                }
                Self::Projection(session) => valid_wire_id(session, 128),
                Self::Worker => false,
            }
    }
}

/// Identifies the Host request whose verified grant can admit developer text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallbackPermit<'a> {
    Job(u64),
    Projection(&'a str),
}

impl<'a> CallbackPermit<'a> {
    fn from_field(scope: FailureScope<'_>, field: &'a str) -> Option<Self> {
        let permit = match scope {
            FailureScope::Job(_) => {
                if !field.bytes().all(|byte| byte.is_ascii_digit()) {
                    return None;
                }
                Self::Job(field.parse().ok()?)
            }
            FailureScope::Projection(_) => Self::Projection(field),
            FailureScope::Worker => return None,
        };
        permit.valid_for(scope).then_some(permit)
    }

    fn valid_for(self, scope: FailureScope<'_>) -> bool {
        match (self, scope) {
            (Self::Job(request), FailureScope::Job(_)) => request != 0,
            (Self::Projection(transfer), FailureScope::Projection(_)) => {
                valid_wire_id(transfer, 128)
            }
            _ => false,
        }
    }
}

impl fmt::Display for CallbackPermit<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Job(request) => request.fmt(out),
            Self::Projection(transfer) => out.write_str(transfer),
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct DevelopmentText<'a> {
    pub permit: CallbackPermit<'a>,
    pub message: &'a str,
    pub truncated: bool,
}

impl fmt::Debug for DevelopmentText<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("DevelopmentText([REDACTED])")
    }
}

impl<'a> DevelopmentText<'a> {
    fn decode(scope: FailureScope<'_>, fields: &mut std::str::Split<'a, char>) -> Option<Self> {
        let permit = CallbackPermit::from_field(scope, fields.next()?)?;
        let truncated = match fields.next()? {
            "0" => false,
            "1" => true,
            _ => return None,
        };
        let message = fields.next()?;
        if message.is_empty() || message.chars().any(char::is_control) {
            return None;
        }
        Some(Self {
            permit,
            message,
            truncated,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DevelopmentNote<'a> {
    pub scope: FailureScope<'a>,
    pub operation: &'a str,
    pub text: DevelopmentText<'a>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FailureLogRecord<'a> {
    pub scope: FailureScope<'a>,
    pub operation: &'a str,
    pub code: &'a str,
    pub subject: &'a str,
    pub origin: Option<FailureOrigin<'a>>,
    /// A panic observation may precede a separate terminal failure.
    pub panic: bool,
    pub detail: Option<DevelopmentText<'a>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LogFrame<'a> {
    Failure(FailureLogRecord<'a>),
    DevelopmentNote(DevelopmentNote<'a>),
    Lost(u64),
}

impl LogFrame<'_> {
    pub fn encode(self, frame: &mut [u8; MAX_FRAME_BYTES]) -> Option<usize> {
        let mut writer = &mut frame[..];
        match self {
            Self::Failure(record) => {
                if !record.valid() {
                    return None;
                }
                let (scope, reference) = record.scope.fields();
                write!(
                    writer,
                    "F1\t{scope}\t{reference}\t{}\t{}\t{}\t{}\t",
                    record.operation,
                    record.code,
                    record.subject,
                    u8::from(record.panic)
                )
                .ok()?;
                if let Some(origin) = record.origin {
                    write!(writer, "{origin}").ok()?;
                }
                if let Some(detail) = record.detail {
                    writer.write_all(b"\t").ok()?;
                    write_development_text(&mut writer, detail.permit, detail.truncated, |out| {
                        out.write_str(detail.message)
                    })?;
                } else {
                    writer.write_all(b"\n").ok()?;
                }
            }
            Self::DevelopmentNote(note) => {
                return encode_note(
                    frame,
                    note.scope,
                    note.operation,
                    note.text.permit,
                    note.text.truncated,
                    |out| out.write_str(note.text.message),
                );
            }
            Self::Lost(count) if count > 0 => writeln!(writer, "L1\t{count}").ok()?,
            _ => return None,
        }
        Some(MAX_FRAME_BYTES - writer.len())
    }
}

/// Format one first-party note directly inside the atomic pipe frame.
pub fn encode_note(
    frame: &mut [u8; MAX_FRAME_BYTES],
    scope: FailureScope<'_>,
    operation: &str,
    permit: CallbackPermit<'_>,
    truncated: bool,
    render: impl FnOnce(&mut dyn fmt::Write) -> fmt::Result,
) -> Option<usize> {
    if !scope.valid_callback(operation) || !permit.valid_for(scope) {
        return None;
    }
    let (kind, reference) = scope.fields();
    let mut writer = &mut frame[..];
    write!(writer, "N1\t{kind}\t{reference}\t{operation}\t").ok()?;
    write_development_text(&mut writer, permit, truncated, render)?;
    Some(MAX_FRAME_BYTES - writer.len())
}

fn write_development_text(
    writer: &mut &mut [u8],
    permit: CallbackPermit<'_>,
    truncated: bool,
    render: impl FnOnce(&mut dyn fmt::Write) -> fmt::Result,
) -> Option<()> {
    write!(writer, "{permit}\t").ok()?;
    let (flags, remaining) = std::mem::take(writer).split_at_mut_checked(2)?;
    let capacity = remaining.len().checked_sub(1)?; // Reserve the newline.
    let mut text = EscapedText {
        bytes: &mut remaining[..capacity],
        len: 0,
        truncated: false,
    };
    if render(&mut text).is_err() && !text.truncated || text.len == 0 {
        return None;
    }
    flags[0] = if text.truncated || truncated {
        b'1'
    } else {
        b'0'
    };
    flags[1] = b'\t';
    let len = text.len;
    *writer = &mut remaining[len..];
    writer.write_all(b"\n").ok()
}

struct EscapedText<'a> {
    bytes: &'a mut [u8],
    len: usize,
    truncated: bool,
}

impl fmt::Write for EscapedText<'_> {
    fn write_str(&mut self, message: &str) -> fmt::Result {
        if self.truncated {
            return Err(fmt::Error);
        }
        for character in message.chars() {
            let mut buffer = [0; 12];
            let encoded = if character.is_control() {
                let mut length = 0;
                for byte in character.escape_default() {
                    buffer[length] = byte as u8;
                    length += 1;
                }
                &buffer[..length]
            } else {
                character.encode_utf8(&mut buffer).as_bytes()
            };
            let end = self.len + encoded.len();
            let Some(destination) = self.bytes.get_mut(self.len..end) else {
                self.truncated = true;
                return Err(fmt::Error);
            };
            destination.copy_from_slice(encoded);
            self.len = end;
        }
        Ok(())
    }
}

impl<'a> LogFrame<'a> {
    pub fn decode(bytes: &'a [u8]) -> Option<Self> {
        if bytes.len() > MAX_FRAME_BYTES {
            return None;
        }
        let text = std::str::from_utf8(bytes).ok()?.strip_suffix('\n')?;
        let mut fields = text.split('\t');
        let frame = match fields.next()? {
            "F1" => {
                let scope = FailureScope::from_fields(fields.next()?, fields.next()?)?;
                let operation = fields.next()?;
                let code = fields.next()?;
                let subject = fields.next()?;
                let panic = match fields.next()? {
                    "0" => false,
                    "1" => true,
                    _ => return None,
                };
                let origin = match fields.next()? {
                    "" => None,
                    origin => {
                        let mut parts = origin.split(':');
                        let file = parts.next()?;
                        let line = parts.next()?.parse().ok()?;
                        let column = parts.next()?.parse().ok()?;
                        if parts.next().is_some() {
                            return None;
                        }
                        Some(FailureOrigin::new(file, line, column)?)
                    }
                };
                let record = FailureLogRecord {
                    scope,
                    operation,
                    code,
                    subject,
                    origin,
                    panic,
                    detail: if fields.clone().next().is_some() {
                        Some(DevelopmentText::decode(scope, &mut fields)?)
                    } else {
                        None
                    },
                };
                if !record.valid() {
                    return None;
                }
                Self::Failure(record)
            }
            "N1" => {
                let scope = FailureScope::from_fields(fields.next()?, fields.next()?)?;
                let operation = fields.next()?;
                if !scope.valid_callback(operation) {
                    return None;
                }
                Self::DevelopmentNote(DevelopmentNote {
                    scope,
                    operation,
                    text: DevelopmentText::decode(scope, &mut fields)?,
                })
            }
            "L1" => {
                let count = fields.next()?.parse().ok()?;
                if count == 0 {
                    return None;
                }
                Self::Lost(count)
            }
            _ => return None,
        };
        fields.next().is_none().then_some(frame)
    }
}

impl FailureLogRecord<'_> {
    fn valid(&self) -> bool {
        let valid_scope = match self.scope {
            FailureScope::Worker => self.panic && self.operation.is_empty(),
            scope => scope.valid_callback(self.operation),
        };
        valid_scope
            && safe_token(self.code)
            && safe_token(self.subject)
            && self
                .detail
                .is_none_or(|detail| self.panic && detail.permit.valid_for(self.scope))
    }
}

fn safe_token(value: &str) -> bool {
    value.len() <= 96
        && value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'+' | b'-'))
        && !value.contains("..")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_is_atomic_bounded_metadata_without_opaque_text() {
        let observation = LogFrame::Failure(FailureLogRecord {
            scope: FailureScope::Job("job-125"),
            operation: "parquet.open.v1",
            code: "parquetCaptureFailed",
            subject: "open",
            origin: FailureOrigin::new("plugins/formats/parquet/native/src/lib.rs", 23, 10),
            panic: false,
            detail: None,
        });
        let mut buffer = [0; MAX_FRAME_BYTES];
        let n = observation.encode(&mut buffer).unwrap();
        assert_eq!(LogFrame::decode(&buffer[..n]), Some(observation));
        assert!(LogFrame::decode(&buffer[..n - 1]).is_none());
        assert!(LogFrame::decode(&[b'a'; MAX_FRAME_BYTES + 1]).is_none());
        assert!(FailureOrigin::new("/private/crates/secret.rs", 1, 1).is_none());
        assert!(FailureOrigin::new("crates/../secret.rs", 1, 1).is_none());
        assert!(LogFrame::decode(b"F1\tw\t\t\tworkerPanic\tsecret/key\t1\t\n").is_none());
    }

    #[test]
    fn developer_frames_stay_atomic_and_escape_whole_characters() {
        let message = format!("first\tline\n\u{1b}{}", "界".repeat(300));
        let mut frame = [0; MAX_FRAME_BYTES];
        let observation = LogFrame::Failure(FailureLogRecord {
            scope: FailureScope::Job("job-125"),
            operation: "parquet.open.v1",
            code: "adapterPanic",
            subject: "callback",
            origin: FailureOrigin::new("plugins/formats/parquet/native/src/lib.rs", 23, 10),
            panic: true,
            detail: Some(DevelopmentText {
                permit: CallbackPermit::Job(7),
                message: &message,
                truncated: false,
            }),
        });
        let written = observation.encode(&mut frame).unwrap();
        let Some(LogFrame::Failure(decoded)) = LogFrame::decode(&frame[..written]) else {
            panic!("expected a panic frame");
        };
        let text = decoded.detail.unwrap();
        assert!(text.truncated && written <= MAX_FRAME_BYTES);
        assert_eq!(text.permit, CallbackPermit::Job(7));
        assert!(text.message.starts_with("first\\tline\\n\\u{1b}界"));
        assert!(text.message.ends_with('界'));

        let written = encode_note(
            &mut frame,
            FailureScope::Projection("session-1"),
            "parquet.schema.v1",
            CallbackPermit::Projection("projection-1-8"),
            false,
            |out| write!(out, "1\t2\n3"),
        )
        .unwrap();
        let Some(LogFrame::DevelopmentNote(decoded)) = LogFrame::decode(&frame[..written]) else {
            panic!("expected a note frame");
        };
        assert_eq!(decoded.text.message, "1\\t2\\n3");
        assert!(!decoded.text.truncated);
        assert!(LogFrame::decode(b"N1\tw\t\tparquet.open.v1\t1\t0\tpayload\n").is_none());
        assert!(LogFrame::decode(b"N1\tj\tjob-1\tparquet.open.v1\t0\t0\tpayload\n").is_none());
        assert!(LogFrame::decode(b"N1\tj\tjob-1\tparquet.open.v1\t1\t0\tbad\rtext\n").is_none());
        assert!(
            LogFrame::decode(b"F1\tj\tjob-1\tparquet.open.v1\tx\ty\t0\t\t2\t0\tbad\n").is_none()
        );
    }
}
