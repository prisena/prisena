//! Bounded FTP control-reply reader (RFC 959 section 4.2).
//!
//! The reader owns one fixed buffer. A line is bounded before it is copied
//! out, multi-line replies are bounded by line count and total bytes, and the
//! buffered remainder is visible so that an `AUTH TLS` upgrade can refuse
//! plaintext bytes that arrived after the 234 reply.

use std::fmt;
use std::io;

use tokio::io::{AsyncRead, AsyncReadExt};

use super::limits::Limits;

#[derive(Clone)]
pub struct Reply {
    pub code: u16,
    /// Every reply line without CRLF, joined by `\n`.
    pub text: Vec<u8>,
    pub lines: usize,
}

impl fmt::Debug for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reply")
            .field("code", &self.code)
            .field("lines", &self.lines)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub enum ReplyError {
    Io(io::Error),
    /// The peer closed the control connection before a complete reply.
    Eof,
    LineTooLong,
    TooManyLines,
    TooLarge,
    Malformed,
}

impl fmt::Display for ReplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "control read failed: {}", error.kind()),
            Self::Eof => f.write_str("control connection closed before a complete reply"),
            Self::LineTooLong => f.write_str("control reply line exceeds the limit"),
            Self::TooManyLines => f.write_str("multi-line reply exceeds the line limit"),
            Self::TooLarge => f.write_str("multi-line reply exceeds the byte limit"),
            Self::Malformed => f.write_str("malformed control reply"),
        }
    }
}

pub struct ReplyReader {
    buf: Box<[u8]>,
    start: usize,
    end: usize,
}

impl ReplyReader {
    pub fn new(limits: &Limits) -> Self {
        let capacity = (limits.reply_line_bytes + 2).max(512);
        Self {
            buf: vec![0; capacity].into_boxed_slice(),
            start: 0,
            end: 0,
        }
    }

    /// Bytes received but not yet consumed by a reply.
    pub fn buffered(&self) -> usize {
        self.end - self.start
    }

    async fn read_line<R: AsyncRead + Unpin>(
        &mut self,
        io: &mut R,
        max_line: usize,
        out: &mut Vec<u8>,
    ) -> Result<(), ReplyError> {
        loop {
            if let Some(offset) = self.buf[self.start..self.end]
                .iter()
                .position(|byte| *byte == b'\n')
            {
                let line_end = self.start + offset;
                let mut line = &self.buf[self.start..line_end];
                if let Some(stripped) = line.strip_suffix(b"\r") {
                    line = stripped;
                }
                if line.len() > max_line {
                    return Err(ReplyError::LineTooLong);
                }
                out.clear();
                out.extend_from_slice(line);
                self.start = line_end + 1;
                return Ok(());
            }
            if self.end - self.start > max_line + 1 {
                return Err(ReplyError::LineTooLong);
            }
            if self.end == self.buf.len() {
                self.buf.copy_within(self.start..self.end, 0);
                self.end -= self.start;
                self.start = 0;
            }
            let read = io
                .read(&mut self.buf[self.end..])
                .await
                .map_err(ReplyError::Io)?;
            if read == 0 {
                return Err(ReplyError::Eof);
            }
            self.end += read;
        }
    }

    pub async fn read_reply<R: AsyncRead + Unpin>(
        &mut self,
        io: &mut R,
        limits: &Limits,
    ) -> Result<Reply, ReplyError> {
        let capacity = limits.reply_line_bytes + 2;
        if capacity > self.buf.len() {
            let mut expanded = vec![0; capacity].into_boxed_slice();
            let buffered = self.buffered();
            expanded[..buffered].copy_from_slice(&self.buf[self.start..self.end]);
            self.buf = expanded;
            self.start = 0;
            self.end = buffered;
        }
        let mut line = Vec::with_capacity(128);
        self.read_line(io, limits.reply_line_bytes, &mut line)
            .await?;
        let code = parse_code(&line).ok_or(ReplyError::Malformed)?;
        let multi = line.get(3) == Some(&b'-');
        if line.len() > 3 && !multi && line[3] != b' ' {
            return Err(ReplyError::Malformed);
        }
        let mut text = line.clone();
        let mut lines = 1;
        if multi {
            loop {
                self.read_line(io, limits.reply_line_bytes, &mut line)
                    .await?;
                lines += 1;
                if lines > limits.reply_lines {
                    return Err(ReplyError::TooManyLines);
                }
                if text.len() + 1 + line.len() > limits.reply_total_bytes {
                    return Err(ReplyError::TooLarge);
                }
                text.push(b'\n');
                text.extend_from_slice(&line);
                let terminal = parse_code(&line) == Some(code)
                    && (line.len() == 3 || line.get(3) == Some(&b' '));
                if terminal {
                    break;
                }
            }
        }
        Ok(Reply { code, text, lines })
    }
}

fn parse_code(line: &[u8]) -> Option<u16> {
    let digits = line.get(..3)?;
    if !digits.iter().all(u8::is_ascii_digit) || !(b'1'..=b'5').contains(&digits[0]) {
        return None;
    }
    Some(
        u16::from(digits[0] - b'0') * 100
            + u16::from(digits[1] - b'0') * 10
            + u16::from(digits[2] - b'0'),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_mlst_profile_can_repeat_a_long_admitted_path() {
        let normal = Limits::default();
        let mlst = Limits {
            reply_line_bytes: normal.mlsd_line_bytes,
            ..normal.clone()
        };
        let mut text = b"211 Features\r\n250-Listing\r\n type=dir; /".to_vec();
        text.resize(text.len() + 4095, b'x');
        text.extend_from_slice(b"\r\n250 End\r\n");
        let mut input = text.as_slice();
        let mut reader = ReplyReader::new(&normal);
        assert_eq!(
            reader.read_reply(&mut input, &normal).await.unwrap().code,
            211
        );
        let widened = reader.read_reply(&mut input, &mlst).await.unwrap();
        assert_eq!(widened.code, 250);
        assert_eq!(widened.lines, 3);
        assert_eq!(reader.buffered(), 0);
    }

    async fn read_all(input: &[u8], limits: &Limits) -> Vec<Result<Reply, String>> {
        let mut reader = ReplyReader::new(limits);
        let mut io = input;
        let mut out = Vec::new();
        loop {
            match reader.read_reply(&mut io, limits).await {
                Ok(reply) => out.push(Ok(reply)),
                Err(ReplyError::Eof) => break,
                Err(error) => {
                    out.push(Err(error.to_string()));
                    break;
                }
            }
        }
        out
    }

    #[tokio::test]
    async fn parses_single_and_multi_line_replies() {
        let limits = Limits::default();
        let replies = read_all(
            b"220 ready\r\n211-Features:\r\n MLST type*;size*;\r\n EPSV\r\n211 End\r\n226\r\n",
            &limits,
        )
        .await;
        let replies: Vec<Reply> = replies.into_iter().map(Result::unwrap).collect();
        assert_eq!(replies.len(), 3);
        assert_eq!(replies[0].code, 220);
        assert_eq!(replies[1].code, 211);
        assert_eq!(replies[1].lines, 4);
        assert_eq!(replies[2].code, 226);
    }

    #[tokio::test]
    async fn multi_line_reply_ends_only_at_matching_code_and_space() {
        let limits = Limits::default();
        let replies = read_all(
            b"226-first\r\n226-still\r\n150 other code\r\n226 done\r\n",
            &limits,
        )
        .await;
        let reply = replies[0].as_ref().unwrap();
        assert_eq!(reply.code, 226);
        assert_eq!(reply.lines, 4);
    }

    #[tokio::test]
    async fn rejects_overlong_lines_before_copying() {
        let limits = Limits {
            reply_line_bytes: 16,
            ..Limits::default()
        };
        let mut input = b"220 ".to_vec();
        input.extend(std::iter::repeat_n(b'a', 4096));
        input.extend_from_slice(b"\r\n");
        let replies = read_all(&input, &limits).await;
        assert_eq!(
            replies[0].as_ref().unwrap_err(),
            "control reply line exceeds the limit"
        );
    }

    #[tokio::test]
    async fn rejects_endless_multi_line_reply() {
        let limits = Limits {
            reply_lines: 8,
            ..Limits::default()
        };
        let mut input = b"220-hello\r\n".to_vec();
        for _ in 0..32 {
            input.extend_from_slice(b" more\r\n");
        }
        let replies = read_all(&input, &limits).await;
        assert_eq!(
            replies[0].as_ref().unwrap_err(),
            "multi-line reply exceeds the line limit"
        );
    }

    #[tokio::test]
    async fn rejects_non_numeric_codes() {
        let limits = Limits::default();
        let replies = read_all(b"2x0 nope\r\n", &limits).await;
        assert_eq!(replies[0].as_ref().unwrap_err(), "malformed control reply");
        let replies = read_all(b"620 out of range\r\n", &limits).await;
        assert_eq!(replies[0].as_ref().unwrap_err(), "malformed control reply");
    }
}
