//! Closed metadata records on FD 204. FD 202's performance protocol is separate.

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FailureLogRecord<'a> {
    pub scope: FailureScope<'a>,
    pub operation: &'a str,
    pub code: &'a str,
    pub subject: &'a str,
    pub origin: Option<FailureOrigin<'a>>,
    /// A panic observation may precede a separate terminal failure.
    pub panic: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LogFrame<'a> {
    Failure(FailureLogRecord<'a>),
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
                let (scope, reference) = match record.scope {
                    FailureScope::Job(job) => ("j", job),
                    FailureScope::Projection(session) => ("p", session),
                    FailureScope::Worker => ("w", ""),
                };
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
                writer.write_all(b"\n").ok()?;
            }
            Self::Lost(count) if count > 0 => writeln!(writer, "L1\t{count}").ok()?,
            _ => return None,
        }
        Some(MAX_FRAME_BYTES - writer.len())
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
                let scope = match (fields.next()?, fields.next()?) {
                    ("j", job) => FailureScope::Job(job),
                    ("p", session) => FailureScope::Projection(session),
                    ("w", "") => FailureScope::Worker,
                    _ => return None,
                };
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
                };
                if !record.valid() {
                    return None;
                }
                Self::Failure(record)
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
            FailureScope::Job(job) => {
                job.strip_prefix("job-")
                    .is_some_and(|id| id.parse::<u64>().is_ok())
                    && valid_wire_id(job, 24)
                    && valid_wire_id(self.operation, 128)
            }
            FailureScope::Projection(session) => {
                valid_wire_id(session, 128) && valid_wire_id(self.operation, 128)
            }
            FailureScope::Worker => self.panic && self.operation.is_empty(),
        };
        valid_scope && safe_token(self.code) && safe_token(self.subject)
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
}
