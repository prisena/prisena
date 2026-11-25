//! Bounded MLSD stream splitting and parsing (RFC 3659 section 7).
//!
//! Lines are found inside one fixed buffer; an overlong line is skipped and
//! counted without being copied. Facts and names are bounded before any
//! entry allocation, and names stay raw bytes: invalid UTF-8 is preserved,
//! never replaced.

use std::io;
use std::ops::Range;

use tokio::io::{AsyncRead, AsyncReadExt};

use super::limits::Limits;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Dir,
    Symlink,
    Other,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: Box<[u8]>,
    pub kind: EntryKind,
    pub size: Option<u64>,
    pub modified_seconds: Option<u64>,
}

/// Client-side counters that keep skipped or unrepresentable lines visible.
#[derive(Clone, Debug, Default)]
pub struct ParseCounters {
    pub lines: u64,
    pub entries: u64,
    pub files: u64,
    pub dirs: u64,
    pub symlinks: u64,
    pub other_kinds: u64,
    /// `type=cdir` / `type=pdir` lines: not children.
    pub cdir_pdir: u64,
    pub oversized_lines: u64,
    pub bare_lf_lines: u64,
    pub no_separator: u64,
    pub empty_names: u64,
    pub long_names: u64,
    pub too_many_facts: u64,
    pub malformed_facts: u64,
    pub slash_or_nul_names: u64,
    pub dot_names: u64,
    pub unterminated_tail: u64,
    /// Kept entries whose size/modify/unique value was malformed or too long.
    pub bad_fact_values: u64,
    /// Kept entries whose raw name is not valid UTF-8.
    pub non_utf8_names: u64,
    /// Kept entries whose name contains ASCII control bytes.
    pub control_byte_names: u64,
}

impl ParseCounters {
    /// Lines the client could not represent as entries.
    pub fn client_skipped(&self) -> u64 {
        self.oversized_lines
            + self.bare_lf_lines
            + self.no_separator
            + self.empty_names
            + self.long_names
            + self.too_many_facts
            + self.malformed_facts
            + self.slash_or_nul_names
            + self.dot_names
            + self.unterminated_tail
    }
}

pub enum Item<'a> {
    Line(&'a [u8]),
    Oversized,
}

/// Splits a byte stream into LF-terminated lines inside one fixed buffer.
pub struct LineSplitter {
    buf: Box<[u8]>,
    start: usize,
    end: usize,
    max_line: usize,
    discarding: bool,
    pub bytes_read: u64,
}

impl LineSplitter {
    pub fn new(limits: &Limits) -> Self {
        let capacity = limits.data_buffer_bytes.max(limits.mlsd_line_bytes + 2);
        Self {
            buf: vec![0; capacity].into_boxed_slice(),
            start: 0,
            end: 0,
            max_line: limits.mlsd_line_bytes,
            discarding: false,
            bytes_read: 0,
        }
    }

    /// Reads more bytes. `Ok(0)` is the transport's end of stream.
    pub async fn fill<R: AsyncRead + Unpin>(
        &mut self,
        io: &mut R,
        quote: usize,
    ) -> io::Result<usize> {
        debug_assert!(quote > 0);
        if self.start > 0 && (self.start == self.end || self.end == self.buf.len()) {
            self.buf.copy_within(self.start..self.end, 0);
            self.end -= self.start;
            self.start = 0;
        }
        if self.end == self.buf.len() {
            // A full buffer without LF is an oversized line: drop it now.
            self.start = 0;
            self.end = 0;
            self.discarding = true;
        }
        let end = self.end + quote.min(self.buf.len() - self.end);
        let read = io.read(&mut self.buf[self.end..end]).await?;
        self.end += read;
        self.bytes_read += read as u64;
        Ok(read)
    }

    /// Next complete line (LF included), an oversized-line marker, or `None`
    /// when more input is needed.
    pub fn next_item(&mut self) -> Option<Item<'_>> {
        loop {
            let pending = &self.buf[self.start..self.end];
            match pending.iter().position(|byte| *byte == b'\n') {
                Some(offset) => {
                    let line_start = self.start;
                    let line_end = self.start + offset + 1;
                    self.start = line_end;
                    if self.discarding {
                        self.discarding = false;
                        return Some(Item::Oversized);
                    }
                    if line_end - line_start > self.max_line {
                        return Some(Item::Oversized);
                    }
                    return Some(Item::Line(&self.buf[line_start..line_end]));
                }
                None => {
                    if !self.discarding && pending.len() > self.max_line {
                        // Do not wait for the LF of a line that is already too long.
                        self.discarding = true;
                        self.start = self.end;
                        continue;
                    }
                    if self.discarding {
                        self.start = self.end;
                    }
                    return None;
                }
            }
        }
    }

    /// Bytes of an unterminated final line at end of stream (or a line being
    /// discarded).
    pub fn residual(&self) -> bool {
        self.discarding || self.end > self.start
    }
}

pub enum Parsed {
    Entry(Entry),
    CdirPdir,
    Skipped,
}

/// Parses one MLSD line (with its CRLF) and updates `counters`.
pub fn parse_line(line: &[u8], limits: &Limits, counters: &mut ParseCounters) -> Parsed {
    counters.lines += 1;
    let Some(line) = line.strip_suffix(b"\n") else {
        counters.unterminated_tail += 1;
        return Parsed::Skipped;
    };
    let Some(line) = line.strip_suffix(b"\r") else {
        counters.bare_lf_lines += 1;
        return Parsed::Skipped;
    };
    let Some(separator) = line.iter().position(|byte| *byte == b' ') else {
        counters.no_separator += 1;
        return Parsed::Skipped;
    };
    let (facts, name) = (&line[..separator], &line[separator + 1..]);
    if name.is_empty() {
        counters.empty_names += 1;
        return Parsed::Skipped;
    }
    if name.len() > limits.name_bytes {
        counters.long_names += 1;
        return Parsed::Skipped;
    }
    if name.contains(&b'/') || name.contains(&0) {
        counters.slash_or_nul_names += 1;
        return Parsed::Skipped;
    }
    if !facts.is_empty() && facts.last() != Some(&b';') {
        counters.malformed_facts += 1;
        return Parsed::Skipped;
    }
    let mut kind = None;
    let mut size = None;
    let mut modify = None;
    let mut bad_value = false;
    let mut count = 0usize;
    for fact in facts.split(|byte| *byte == b';') {
        if fact.is_empty() {
            continue;
        }
        count += 1;
        if count > limits.mlsd_facts {
            counters.too_many_facts += 1;
            return Parsed::Skipped;
        }
        let Some(equals) = fact.iter().position(|byte| *byte == b'=') else {
            counters.malformed_facts += 1;
            return Parsed::Skipped;
        };
        let (key, value) = (&fact[..equals], &fact[equals + 1..]);
        if key.is_empty()
            || !key
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        {
            counters.malformed_facts += 1;
            return Parsed::Skipped;
        }
        if key.eq_ignore_ascii_case(b"type") {
            if value.eq_ignore_ascii_case(b"cdir") || value.eq_ignore_ascii_case(b"pdir") {
                counters.cdir_pdir += 1;
                return Parsed::CdirPdir;
            }
            kind = Some(if value.eq_ignore_ascii_case(b"file") {
                EntryKind::File
            } else if value.eq_ignore_ascii_case(b"dir") {
                EntryKind::Dir
            } else if starts_with_ignore_case(value, b"os.unix=slink")
                || value.eq_ignore_ascii_case(b"os.unix=symlink")
            {
                EntryKind::Symlink
            } else {
                EntryKind::Other
            });
        } else if key.eq_ignore_ascii_case(b"size") {
            match parse_u64(value) {
                Some(parsed) => size = Some(parsed),
                None => bad_value = true,
            }
        } else if key.eq_ignore_ascii_case(b"modify") {
            match parse_modify(value) {
                Some(parsed) => modify = Some(parsed),
                None => bad_value = true,
            }
        } else if key.eq_ignore_ascii_case(b"unique") && value.len() > limits.unique_bytes {
            bad_value = true;
        }
    }
    if name == b"." || name == b".." {
        counters.dot_names += 1;
        return Parsed::Skipped;
    }
    let kind = kind.unwrap_or(EntryKind::Other);
    counters.entries += 1;
    match kind {
        EntryKind::File => counters.files += 1,
        EntryKind::Dir => counters.dirs += 1,
        EntryKind::Symlink => counters.symlinks += 1,
        EntryKind::Other => counters.other_kinds += 1,
    }
    if bad_value {
        counters.bad_fact_values += 1;
    }
    if std::str::from_utf8(name).is_err() {
        counters.non_utf8_names += 1;
    }
    if name.iter().any(u8::is_ascii_control) {
        counters.control_byte_names += 1;
    }
    Parsed::Entry(Entry {
        name: name.into(),
        kind,
        size,
        modified_seconds: modify,
    })
}

fn starts_with_ignore_case(value: &[u8], prefix: &[u8]) -> bool {
    value.len() >= prefix.len() && value[..prefix.len()].eq_ignore_ascii_case(prefix)
}

pub(super) fn parse_u64(value: &[u8]) -> Option<u64> {
    if value.is_empty() || value.len() > 20 || !value.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut out: u64 = 0;
    for digit in value {
        out = out.checked_mul(10)?.checked_add(u64::from(digit - b'0'))?;
    }
    Some(out)
}

/// RFC 3659 §2.3 time-val: `YYYYMMDDHHMMSS[.fraction]`, always UTC.
fn parse_modify(value: &[u8]) -> Option<u64> {
    u64::try_from(parse_modified_time(value)?.unix_seconds).ok()
}

pub(super) fn parse_modified_time(value: &[u8]) -> Option<super::FtpsModifiedTime> {
    let (digits, fraction) = match value.iter().position(|byte| *byte == b'.') {
        Some(dot) => (&value[..dot], Some(&value[dot + 1..])),
        None => (value, None),
    };
    if digits.len() != 14 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let number = |range: Range<usize>| {
        digits[range]
            .iter()
            .fold(0u32, |out, digit| out * 10 + u32::from(digit - b'0'))
    };
    let (year, month, day) = (number(0..4), number(4..6), number(6..8));
    let (hour, minute, second) = (number(8..10), number(10..12), number(12..14));
    if year == 0
        || !(1..=12).contains(&month)
        || day == 0
        || day > days_in_month(year, month)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    let (nanoseconds, fractional_digits) = match fraction {
        None => (0, 0),
        Some(part) if (1..=9).contains(&part.len()) && part.iter().all(u8::is_ascii_digit) => {
            let digits = part.len() as u8;
            let units = part
                .iter()
                .fold(0u32, |value, digit| value * 10 + u32::from(digit - b'0'));
            (units * 10u32.pow(u32::from(9 - digits)), digits)
        }
        Some(_) => return None,
    };
    let days = days_from_civil(i64::from(year), month, day);
    Some(super::FtpsModifiedTime {
        unix_seconds: days * 86_400 + i64::from(hour * 3_600 + minute * 60 + second),
        nanoseconds,
        fractional_digits,
    })
}

fn days_in_month(year: u32, month: u32) -> u32 {
    let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    }
}

/// Days since 1970-01-01 in the proleptic Gregorian calendar (H. Hinnant's
/// `days_from_civil`).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = i64::from(month);
    let day_of_year =
        (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_all(input: &[u8], limits: &Limits) -> (Vec<Entry>, ParseCounters, bool) {
        let mut splitter = LineSplitter::new(limits);
        let mut counters = ParseCounters::default();
        let mut entries = Vec::new();
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        rt.block_on(async {
            let mut io = input;
            loop {
                while let Some(item) = splitter.next_item() {
                    match item {
                        Item::Oversized => {
                            counters.lines += 1;
                            counters.oversized_lines += 1;
                        }
                        Item::Line(line) => {
                            if let Parsed::Entry(entry) = parse_line(line, limits, &mut counters) {
                                entries.push(entry);
                            }
                        }
                    }
                }
                if splitter.fill(&mut io, usize::MAX).await.unwrap() == 0 {
                    break;
                }
            }
        });
        let residual = splitter.residual();
        (entries, counters, residual)
    }

    #[tokio::test]
    async fn window_quote_caps_even_an_unrepresentable_line() {
        let mut splitter = LineSplitter::new(&Limits::default());
        let input = vec![b'x'; 20_000];
        let mut source = input.as_slice();
        assert_eq!(splitter.fill(&mut source, 3_000).await.unwrap(), 3_000);
        assert_eq!(source.len(), 17_000);
        assert!(splitter.next_item().is_none());
        assert_eq!(splitter.fill(&mut source, 7_000).await.unwrap(), 7_000);
        assert!(splitter.next_item().is_none());
        assert!(splitter.residual());
        assert_eq!(splitter.bytes_read, 10_000);
    }

    #[test]
    fn parses_facts_and_keeps_raw_names() {
        let limits = Limits::default();
        let input = b"type=cdir;modify=20261029000000; .\r\n\
type=pdir;modify=20261029000000; ..\r\n\
type=file;size=1234;modify=20261029101112;unique=801g2;UNIX.mode=0644; name with spaces.txt\r\n\
type=dir;modify=20261029101112; sub;dir\r\n\
type=file;size=1; \xe9\xff raw\r\n\
type=OS.unix=slink:/target;size=7; link\r\n\
type=file;size=0;  leading-space.txt\r\n";
        let (entries, counters, residual) = parse_all(input, &limits);
        assert!(!residual);
        assert_eq!(counters.cdir_pdir, 2);
        assert_eq!(counters.entries, 5);
        assert_eq!(counters.client_skipped(), 0);
        assert_eq!(&*entries[0].name, b"name with spaces.txt");
        assert_eq!(entries[0].size, Some(1234));
        assert_eq!(entries[0].modified_seconds, Some(1_793_268_672));
        assert_eq!(entries[1].kind, EntryKind::Dir);
        assert_eq!(&*entries[1].name, b"sub;dir");
        assert_eq!(&*entries[2].name, b"\xe9\xff raw");
        assert_eq!(counters.non_utf8_names, 1);
        assert_eq!(entries[3].kind, EntryKind::Symlink);
        assert_eq!(&*entries[4].name, b" leading-space.txt");
    }

    #[test]
    fn counts_malformed_lines_instead_of_dropping_them_silently() {
        let limits = Limits {
            mlsd_facts: 3,
            name_bytes: 8,
            ..Limits::default()
        };
        let input = b"type=file;size=1; bare-lf\n\
type=file;size=1;nospace\r\n\
type=file; \r\n\
type=file; much-too-long-name\r\n\
a=1;b=2;c=3;d=4; facts\r\n\
type=file;size=x; badsize\r\n\
type=file; a/b\r\n\
type=file;noequals; x\r\n\
type=file; tail-without-crlf";
        let (entries, counters, residual) = parse_all(input, &limits);
        assert!(residual, "unterminated final line stays visible");
        assert_eq!(counters.bare_lf_lines, 1);
        assert_eq!(counters.no_separator, 1);
        assert_eq!(counters.empty_names, 1);
        assert_eq!(counters.long_names, 1);
        assert_eq!(counters.too_many_facts, 1);
        assert_eq!(counters.slash_or_nul_names, 1);
        assert_eq!(counters.malformed_facts, 1);
        assert_eq!(entries.len(), 1);
        assert_eq!(counters.bad_fact_values, 1);
        assert_eq!(entries[0].size, None);
    }

    #[test]
    fn oversized_line_is_skipped_without_buffer_growth() {
        let limits = Limits {
            mlsd_line_bytes: 64,
            data_buffer_bytes: 128,
            ..Limits::default()
        };
        let mut input = b"type=file; ok-1\r\n".to_vec();
        input.extend_from_slice(b"type=file; ");
        input.extend(std::iter::repeat_n(b'x', 100_000));
        input.extend_from_slice(b"\r\ntype=file; ok-2\r\n");
        let (entries, counters, residual) = parse_all(&input, &limits);
        assert!(!residual);
        assert_eq!(counters.oversized_lines, 1);
        let names: Vec<&[u8]> = entries.iter().map(|entry| &*entry.name).collect();
        assert_eq!(names, vec![&b"ok-1"[..], &b"ok-2"[..]]);
    }
}
