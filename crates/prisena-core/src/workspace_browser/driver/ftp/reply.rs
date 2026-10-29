//! Bounded FTP control-reply reader (RFC 959 §4.2).
//!
//! The reader owns one fixed buffer. A line is bounded before it is copied
//! out, a multi-line reply is bounded by line count and total bytes before
//! its text grows, and the buffered remainder stays visible so the `AUTH TLS`
//! upgrade can refuse plaintext bytes that arrived after the 234 reply. A
//! caller's byte budget caps every socket read, so a Slice or cleanup byte
//! allowance is never overrun by a reply.

use std::fmt;
use std::io;

use tokio::io::{AsyncRead, AsyncReadExt};

use super::failure::ReplyBound;
use super::limits::{FtpProtocolLimits, reply_buffer_capacity};

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct Reply {
    pub code: u16,
    /// Every reply line without CRLF, joined by `\n`. Evidence only: never a
    /// locator, and never copied into a failure or the WebView.
    pub text: Vec<u8>,
    pub lines: usize,
}

impl Reply {
    pub(crate) fn class(&self) -> u16 {
        self.code / 100
    }

    pub(crate) fn is_preliminary(&self) -> bool {
        self.class() == 1
    }
}

/// Code and line count only; reply text may name server paths or users.
impl fmt::Debug for Reply {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Reply({}, {} line(s))", self.code, self.lines)
    }
}

#[derive(Debug)]
pub(crate) enum ReplyError {
    Io(io::Error),
    /// The peer closed the control connection before a complete reply.
    Eof,
    Bound(ReplyBound),
    /// The caller's byte budget ran out before a complete reply.
    Budget,
}

pub(crate) struct ReplyReader {
    buf: Box<[u8]>,
    start: usize,
    end: usize,
    /// Every byte read from the peer, for the operation's source-byte cost.
    pub bytes_read: u64,
}

impl ReplyReader {
    pub(crate) fn new(limits: &FtpProtocolLimits) -> Self {
        Self {
            buf: vec![0; reply_buffer_capacity(limits)].into_boxed_slice(),
            start: 0,
            end: 0,
            bytes_read: 0,
        }
    }

    /// Bytes received but not yet consumed by a reply.
    pub(crate) fn buffered(&self) -> usize {
        self.end - self.start
    }

    /// Appends the next line (without CR LF) to `out`, refusing it before the
    /// copy when it exceeds `max_line` or would exceed `max_total` in `out`.
    /// Socket reads never exceed `budget`, which is debited by every read.
    async fn read_line<R: AsyncRead + Unpin>(
        &mut self,
        io: &mut R,
        max_line: usize,
        max_total: usize,
        out: &mut Vec<u8>,
        budget: &mut u64,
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
                    return Err(ReplyError::Bound(ReplyBound::LineTooLong));
                }
                if out.len() + line.len() > max_total {
                    return Err(ReplyError::Bound(ReplyBound::TooLarge));
                }
                out.extend_from_slice(line);
                self.start = line_end + 1;
                return Ok(());
            }
            if self.end - self.start > max_line + 1 {
                return Err(ReplyError::Bound(ReplyBound::LineTooLong));
            }
            if self.end == self.buf.len() {
                self.buf.copy_within(self.start..self.end, 0);
                self.end -= self.start;
                self.start = 0;
            }
            if *budget == 0 {
                return Err(ReplyError::Budget);
            }
            let room =
                (self.buf.len() - self.end).min(usize::try_from(*budget).unwrap_or(usize::MAX));
            let read = io
                .read(&mut self.buf[self.end..self.end + room])
                .await
                .map_err(ReplyError::Io)?;
            if read == 0 {
                return Err(ReplyError::Eof);
            }
            self.end += read;
            self.bytes_read += read as u64;
            *budget -= read as u64;
        }
    }

    pub(crate) async fn read_reply<R: AsyncRead + Unpin>(
        &mut self,
        io: &mut R,
        limits: &FtpProtocolLimits,
    ) -> Result<Reply, ReplyError> {
        let mut unbounded = u64::MAX;
        self.read_reply_within(io, limits, &mut unbounded).await
    }

    /// One reply whose socket reads together stay within `budget`.
    pub(crate) async fn read_reply_within<R: AsyncRead + Unpin>(
        &mut self,
        io: &mut R,
        limits: &FtpProtocolLimits,
        budget: &mut u64,
    ) -> Result<Reply, ReplyError> {
        let max_line = limits.reply_line_bytes;
        let max_total = limits.reply_total_bytes;
        let mut text = Vec::with_capacity(max_line.min(256));
        self.read_line(io, max_line, max_total, &mut text, budget)
            .await?;
        let code = parse_code(&text).ok_or(ReplyError::Bound(ReplyBound::Malformed))?;
        let multi = text.get(3) == Some(&b'-');
        if text.len() > 3 && !multi && text[3] != b' ' {
            return Err(ReplyError::Bound(ReplyBound::Malformed));
        }
        let mut lines = 1;
        if multi {
            loop {
                if lines == limits.reply_lines {
                    return Err(ReplyError::Bound(ReplyBound::TooManyLines));
                }
                if text.len() + 1 > max_total {
                    return Err(ReplyError::Bound(ReplyBound::TooLarge));
                }
                text.push(b'\n');
                let line_start = text.len();
                self.read_line(io, max_line, max_total, &mut text, budget)
                    .await?;
                lines += 1;
                let line = &text[line_start..];
                if parse_code(line) == Some(code) && (line.len() == 3 || line.get(3) == Some(&b' '))
                {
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

    async fn read_all(input: &[u8], limits: &FtpProtocolLimits) -> Vec<Result<Reply, String>> {
        let mut reader = ReplyReader::new(limits);
        let mut io = input;
        let mut out = Vec::new();
        loop {
            match reader.read_reply(&mut io, limits).await {
                Ok(reply) => out.push(Ok(reply)),
                Err(ReplyError::Eof) => break,
                Err(error) => {
                    out.push(Err(format!("{error:?}")));
                    break;
                }
            }
        }
        out
    }

    #[tokio::test]
    async fn parses_single_and_multi_line_replies() {
        let limits = FtpProtocolLimits::prototype();
        let replies = read_all(
            b"220 ready\r\n211-Features:\r\n MLST type*;size*;\r\n EPSV\r\n211 End\r\n226\r\n",
            &limits,
        )
        .await;
        let replies: Vec<Reply> = replies.into_iter().map(Result::unwrap).collect();
        assert_eq!(replies.len(), 3);
        assert_eq!(replies[0].code, 220);
        assert_eq!((replies[1].code, replies[1].lines), (211, 4));
        assert_eq!(
            replies[1].text,
            b"211-Features:\n MLST type*;size*;\n EPSV\n211 End"
        );
        assert_eq!(replies[2].code, 226);
    }

    #[tokio::test]
    async fn multi_line_reply_ends_only_at_matching_code_and_space() {
        let limits = FtpProtocolLimits::prototype();
        let replies = read_all(
            b"226-first\r\n226-still\r\n150 other code\r\n226 done\r\n",
            &limits,
        )
        .await;
        let reply = replies[0].as_ref().unwrap();
        assert_eq!((reply.code, reply.lines), (226, 4));
    }

    #[tokio::test]
    async fn refuses_overlong_lines_before_copying_them() {
        let limits = FtpProtocolLimits {
            reply_line_bytes: 16,
            ..FtpProtocolLimits::prototype()
        };
        let mut reader = ReplyReader::new(&limits);
        let mut input = b"220 ".to_vec();
        input.extend(std::iter::repeat_n(b'a', 4096));
        input.extend_from_slice(b"\r\n");
        let mut io = input.as_slice();
        let error = reader.read_reply(&mut io, &limits).await.unwrap_err();
        assert!(matches!(error, ReplyError::Bound(ReplyBound::LineTooLong)));
        // The fixed buffer never grew to hold the line.
        assert_eq!(reader.buf.len(), 512);
        assert!(reader.bytes_read < 4096);
    }

    #[tokio::test]
    async fn refuses_endless_or_oversized_multi_line_replies() {
        let limits = FtpProtocolLimits {
            reply_lines: 8,
            ..FtpProtocolLimits::prototype()
        };
        let mut input = b"220-hello\r\n".to_vec();
        for _ in 0..32 {
            input.extend_from_slice(b" more\r\n");
        }
        let replies = read_all(&input, &limits).await;
        assert_eq!(replies[0].as_ref().unwrap_err(), "Bound(TooManyLines)");
        let limits = FtpProtocolLimits {
            reply_total_bytes: 64,
            reply_line_bytes: 32,
            ..FtpProtocolLimits::prototype()
        };
        let replies = read_all(&input, &limits).await;
        assert_eq!(replies[0].as_ref().unwrap_err(), "Bound(TooLarge)");
    }

    #[tokio::test]
    async fn refuses_non_numeric_and_out_of_range_codes() {
        let limits = FtpProtocolLimits::prototype();
        for input in [&b"2x0 nope\r\n"[..], b"620 out of range\r\n", b"220x\r\n"] {
            let replies = read_all(input, &limits).await;
            assert_eq!(replies[0].as_ref().unwrap_err(), "Bound(Malformed)");
        }
    }

    #[tokio::test]
    async fn a_byte_budget_caps_every_socket_read() {
        let limits = FtpProtocolLimits::prototype();
        let input = b"226-first line of a long reply\r\n226 done\r\n";
        let mut reader = ReplyReader::new(&limits);
        let mut io = &input[..];
        let mut budget = 10;
        let error = reader
            .read_reply_within(&mut io, &limits, &mut budget)
            .await
            .unwrap_err();
        assert!(matches!(error, ReplyError::Budget));
        assert_eq!((reader.bytes_read, budget), (10, 0));
        let mut reader = ReplyReader::new(&limits);
        let mut io = &input[..];
        let mut budget = input.len() as u64;
        let reply = reader
            .read_reply_within(&mut io, &limits, &mut budget)
            .await
            .unwrap();
        assert_eq!((reply.code, budget), (226, 0));
    }

    #[test]
    fn debug_shows_codes_not_server_text() {
        let reply = Reply {
            code: 331,
            text: b"331 Password required for alice".to_vec(),
            lines: 1,
        };
        assert_eq!(format!("{reply:?}"), "Reply(331, 1 line(s))");
    }
}
