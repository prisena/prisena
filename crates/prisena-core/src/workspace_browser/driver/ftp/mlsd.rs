//! Bounded MLSD stream splitting and parsing (RFC 3659 §7).
//!
//! Lines are found inside one fixed buffer; an overlong line is skipped and
//! counted without being copied. Facts and names are bounded before any
//! entry allocation, and names stay raw bytes: invalid UTF-8, spaces,
//! leading spaces and control bytes are preserved, never replaced or
//! trimmed. Every line the client cannot use is counted, never dropped
//! silently, so a successful end can still degrade to KnownTruncated.

use std::io;
use std::ops::Range;

use tokio::io::{AsyncRead, AsyncReadExt};

use super::limits::FtpProtocolLimits;
use crate::workspace_browser::contract::{
    HandleIncarnation, NativeEntry, NativeObjectIdentity, RawKey, RawName,
};
use crate::workspace_browser::wire::{
    BrowserComparator, BrowserEntryKind, BrowserFacet, BrowserModifiedTime, BrowserTimePrecision,
};

/// Client-side counters that keep skipped or unrepresentable lines visible.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ParseCounters {
    pub lines: u64,
    pub entries: u64,
    /// `type=cdir`/`type=pdir` lines and `.`/`..` names: not children.
    pub self_references: u64,
    pub oversized_lines: u64,
    pub bare_lf_lines: u64,
    pub no_separator: u64,
    pub empty_names: u64,
    pub too_many_facts: u64,
    pub malformed_facts: u64,
    pub unterminated_tail: u64,
    pub long_names: u64,
    pub slash_or_nul_names: u64,
    /// Kept entries whose size/modify/unique value was malformed or too long.
    pub bad_fact_values: u64,
    /// Kept entries with a `type` this client does not model.
    pub unsupported_types: u64,
    /// Kept entries whose raw name is not valid UTF-8.
    pub non_utf8_names: u64,
    /// Kept entries whose raw name contains ASCII control bytes.
    pub control_byte_names: u64,
}

impl ParseCounters {
    /// Lines the client could not parse as an entry at all.
    pub(crate) fn client_skipped(&self) -> u64 {
        self.oversized_lines
            + self.bare_lf_lines
            + self.no_separator
            + self.empty_names
            + self.too_many_facts
            + self.malformed_facts
            + self.unterminated_tail
    }

    /// Parsed entries whose name cannot be a raw child name here.
    pub(crate) fn unrepresentable(&self) -> u64 {
        self.long_names + self.slash_or_nul_names
    }
}

pub(crate) enum Item<'a> {
    Line(&'a [u8]),
    Oversized,
}

/// Splits a byte stream into LF-terminated lines inside one fixed buffer.
pub(crate) struct LineSplitter {
    buf: Box<[u8]>,
    start: usize,
    end: usize,
    max_line: usize,
    discarding: bool,
    pub bytes_read: u64,
}

impl LineSplitter {
    pub(crate) fn new(limits: &FtpProtocolLimits) -> Self {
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

    /// Reads at most `max` (at least one) more bytes, so a window or Slice
    /// byte quote is never overrun by one read. `Ok(0)` is the transport's
    /// end of stream; on TLS it is returned only after `close_notify`.
    pub(crate) async fn fill<R: AsyncRead + Unpin>(
        &mut self,
        io: &mut R,
        max: usize,
    ) -> io::Result<usize> {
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
        let room = (self.buf.len() - self.end).min(max.max(1));
        let read = io.read(&mut self.buf[self.end..self.end + room]).await?;
        self.end += read;
        self.bytes_read += read as u64;
        Ok(read)
    }

    /// Next complete line (LF included), an oversized-line marker, or `None`
    /// when more input is needed.
    pub(crate) fn next_item(&mut self) -> Option<Item<'_>> {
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

    /// An unterminated final line, or a line still being discarded.
    pub(crate) fn residual(&self) -> bool {
        self.discarding || self.end > self.start
    }

    /// Bytes read but not yet split into lines (read-ahead).
    pub(crate) fn buffered(&self) -> usize {
        self.end - self.start
    }
}

pub(crate) enum Parsed {
    Entry(NativeEntry),
    SelfReference,
    Skipped,
}

/// Parses one MLSD line (with its CRLF) into a raw-name entry.
pub(crate) fn parse_line(
    line: &[u8],
    limits: &FtpProtocolLimits,
    incarnation: HandleIncarnation,
    counters: &mut ParseCounters,
) -> Parsed {
    counters.lines += 1;
    let Some(line) = line.strip_suffix(b"\n") else {
        counters.unterminated_tail += 1;
        return Parsed::Skipped;
    };
    let Some(line) = line.strip_suffix(b"\r") else {
        counters.bare_lf_lines += 1;
        return Parsed::Skipped;
    };
    // facts SP pathname: the first space ends the facts; every later byte,
    // including further spaces, belongs to the raw name.
    let Some(separator) = line.iter().position(|byte| *byte == b' ') else {
        counters.no_separator += 1;
        return Parsed::Skipped;
    };
    let (facts, name) = (&line[..separator], &line[separator + 1..]);
    if name.is_empty() {
        counters.empty_names += 1;
        return Parsed::Skipped;
    }
    if !facts.is_empty() && facts.last() != Some(&b';') {
        counters.malformed_facts += 1;
        return Parsed::Skipped;
    }
    let facts = match parse_facts(facts, limits) {
        Ok(facts) => facts,
        Err(FactsRefusal::TooMany) => {
            counters.too_many_facts += 1;
            return Parsed::Skipped;
        }
        Err(FactsRefusal::Malformed) => {
            counters.malformed_facts += 1;
            return Parsed::Skipped;
        }
    };
    let kind = match facts.kind {
        Some(FactKind::SelfReference) => {
            counters.self_references += 1;
            return Parsed::SelfReference;
        }
        Some(FactKind::Entry(kind)) => Some(kind),
        None => None,
    };
    let (size, modified, unique, bad_value) =
        (facts.size, facts.modified, facts.unique, facts.bad_value);
    if name == b"." || name == b".." {
        counters.self_references += 1;
        return Parsed::SelfReference;
    }
    if name.len() > limits.name_bytes {
        counters.long_names += 1;
        return Parsed::Skipped;
    }
    if name.contains(&b'/') || name.contains(&0) {
        counters.slash_or_nul_names += 1;
        return Parsed::Skipped;
    }
    let Ok(raw) = RawName::new(name.to_vec(), limits.name_bytes) else {
        counters.long_names += 1;
        return Parsed::Skipped;
    };
    let kind = kind.unwrap_or(BrowserEntryKind::Unknown);
    counters.entries += 1;
    if kind == BrowserEntryKind::Unsupported {
        counters.unsupported_types += 1;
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
    Parsed::Entry(NativeEntry {
        key: RawKey {
            name: raw,
            // MLSD order is unspecified; no global name order is claimed.
            comparator: BrowserComparator::NoGlobalOrder,
            facet: BrowserFacet::Name,
        },
        kind,
        // RFC 3659 unique: same object within this control connection only.
        identity: unique.map(|value| NativeObjectIdentity::ConnectionScoped {
            incarnation,
            value: value.to_vec(),
        }),
        // A directory's size fact is not a content length.
        size: size.filter(|_| kind == BrowserEntryKind::File),
        modified,
        etag: None,
    })
}

/// A `type` fact: a listed object, or `cdir`/`pdir`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FactKind {
    Entry(BrowserEntryKind),
    SelfReference,
}

/// The facts of one MLSD or MLST fact line that this client models.
struct Facts<'a> {
    kind: Option<FactKind>,
    size: Option<u64>,
    modified: Option<BrowserModifiedTime>,
    unique: Option<&'a [u8]>,
    bad_value: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FactsRefusal {
    TooMany,
    Malformed,
}

/// Parses `fact=value;` pairs (RFC 3659 §7.1) within the fact bound. A
/// `type=cdir`/`pdir` fact stops the scan: such a line is never a child.
fn parse_facts<'a>(facts: &'a [u8], limits: &FtpProtocolLimits) -> Result<Facts<'a>, FactsRefusal> {
    let mut parsed = Facts {
        kind: None,
        size: None,
        modified: None,
        unique: None,
        bad_value: false,
    };
    if !facts.is_empty() && facts.last() != Some(&b';') {
        return Err(FactsRefusal::Malformed);
    }
    let mut count = 0usize;
    for fact in facts.split(|byte| *byte == b';') {
        if fact.is_empty() {
            continue;
        }
        count += 1;
        if count > limits.mlsd_facts {
            return Err(FactsRefusal::TooMany);
        }
        let Some(equals) = fact.iter().position(|byte| *byte == b'=') else {
            return Err(FactsRefusal::Malformed);
        };
        let (key, value) = (&fact[..equals], &fact[equals + 1..]);
        if key.is_empty()
            || !key
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        {
            return Err(FactsRefusal::Malformed);
        }
        if key.eq_ignore_ascii_case(b"type") {
            if value.eq_ignore_ascii_case(b"cdir") || value.eq_ignore_ascii_case(b"pdir") {
                parsed.kind = Some(FactKind::SelfReference);
                return Ok(parsed);
            }
            parsed.kind = Some(FactKind::Entry(entry_kind(value)));
        } else if key.eq_ignore_ascii_case(b"size") {
            match parse_u64(value) {
                Some(value) => parsed.size = Some(value),
                None => parsed.bad_value = true,
            }
        } else if key.eq_ignore_ascii_case(b"modify") {
            match parse_modify(value) {
                Some(value) => parsed.modified = Some(value),
                None => parsed.bad_value = true,
            }
        } else if key.eq_ignore_ascii_case(b"unique") {
            if value.len() <= limits.unique_bytes && !value.is_empty() {
                parsed.unique = Some(value);
            } else {
                parsed.bad_value = true;
            }
        }
    }
    Ok(parsed)
}

/// What an MLST reply's one fact line (RFC 3659 §7.2: a single space, the
/// facts, a space and the pathname) says the object is, parsed with the
/// MLSD fact rules: `Some(None)` is a directory (`dir`, or `cdir`/`pdir`
/// naming the path itself), `Some(Some(kind))` any other type, and `None`
/// no usable fact line. The pathname is never used: the server may spell
/// the path its own way, and a string path proves nothing more.
pub(crate) fn mlst_kind(
    reply_text: &[u8],
    limits: &FtpProtocolLimits,
) -> Option<Option<BrowserEntryKind>> {
    let line = reply_text
        .split(|byte| *byte == b'\n')
        .skip(1)
        .find(|line| {
            line.first() == Some(&b' ') && line.get(1).is_some_and(|byte| *byte != b' ')
        })?;
    let line = &line[1..];
    let separator = line.iter().position(|byte| *byte == b' ')?;
    if separator + 1 >= line.len() {
        return None;
    }
    let facts = parse_facts(&line[..separator], limits).ok()?;
    match facts.kind {
        Some(FactKind::SelfReference) | Some(FactKind::Entry(BrowserEntryKind::Directory)) => {
            Some(None)
        }
        Some(FactKind::Entry(kind)) => Some(Some(kind)),
        None => Some(Some(BrowserEntryKind::Unknown)),
    }
}

/// Retained bytes of one entry as handed to the core.
pub(crate) fn retained_bytes(entry: &NativeEntry) -> usize {
    let identity = match &entry.identity {
        Some(NativeObjectIdentity::ConnectionScoped { value, .. }) => value.capacity(),
        _ => 0,
    };
    std::mem::size_of::<NativeEntry>() + entry.key.name.bytes().len() + identity
}

fn entry_kind(value: &[u8]) -> BrowserEntryKind {
    if value.eq_ignore_ascii_case(b"file") {
        BrowserEntryKind::File
    } else if value.eq_ignore_ascii_case(b"dir") {
        BrowserEntryKind::Directory
    } else if starts_with_ignore_case(value, b"os.unix=slink")
        || value.eq_ignore_ascii_case(b"os.unix=symlink")
    {
        BrowserEntryKind::Symlink
    } else {
        BrowserEntryKind::Unsupported
    }
}

fn starts_with_ignore_case(value: &[u8], prefix: &[u8]) -> bool {
    value.len() >= prefix.len() && value[..prefix.len()].eq_ignore_ascii_case(prefix)
}

pub(super) fn parse_u64(value: &[u8]) -> Option<u64> {
    if value.is_empty() || value.len() > 20 || !value.iter().all(u8::is_ascii_digit) {
        return None;
    }
    value.iter().try_fold(0u64, |out, digit| {
        out.checked_mul(10)?.checked_add(u64::from(digit - b'0'))
    })
}

/// RFC 3659 §2.3 time-val: `YYYYMMDDHHMMSS[.fraction]`, always UTC.
pub(crate) fn parse_modify(value: &[u8]) -> Option<BrowserModifiedTime> {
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
    let (nanoseconds, precision) = match fraction {
        None => (0, BrowserTimePrecision::Seconds),
        Some(fraction)
            if (1..=9).contains(&fraction.len()) && fraction.iter().all(u8::is_ascii_digit) =>
        {
            let value = fraction
                .iter()
                .fold(0u32, |out, digit| out * 10 + u32::from(digit - b'0'));
            let scale = 10u32.pow(9 - fraction.len() as u32);
            let precision = if fraction.len() <= 3 {
                BrowserTimePrecision::Milliseconds
            } else {
                BrowserTimePrecision::Nanoseconds
            };
            (value * scale, precision)
        }
        Some(_) => return None,
    };
    let days = days_from_civil(i64::from(year), month, day);
    let unix_seconds = days * 86_400 + i64::from(hour * 3_600 + minute * 60 + second);
    Some(BrowserModifiedTime {
        unix_seconds,
        nanoseconds,
        precision,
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

    const INCARNATION: HandleIncarnation = HandleIncarnation(7);

    fn parse_all(
        input: &[u8],
        limits: &FtpProtocolLimits,
    ) -> (Vec<NativeEntry>, ParseCounters, bool) {
        let mut splitter = LineSplitter::new(limits);
        let mut counters = ParseCounters::default();
        let mut entries = Vec::new();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        runtime.block_on(async {
            let mut io = input;
            loop {
                while let Some(item) = splitter.next_item() {
                    match item {
                        Item::Oversized => {
                            counters.lines += 1;
                            counters.oversized_lines += 1;
                        }
                        Item::Line(line) => {
                            if let Parsed::Entry(entry) =
                                parse_line(line, limits, INCARNATION, &mut counters)
                            {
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

    fn name(entry: &NativeEntry) -> &[u8] {
        entry.key.name.bytes()
    }

    #[test]
    fn parses_facts_and_keeps_raw_names_verbatim() {
        let limits = FtpProtocolLimits::prototype();
        let input = b"type=cdir;modify=20261029000000; .\r\n\
type=pdir;modify=20261029000000; ..\r\n\
type=file;size=1234;modify=20261029101112.5;unique=801g2;UNIX.mode=0644; name with spaces.txt\r\n\
type=dir;size=4096;modify=20261029101112; sub;dir\r\n\
type=file;size=1; \xe9\xff raw\r\n\
type=OS.unix=slink:/target;size=7; link\r\n\
type=file;size=0;  leading-space.txt\r\n\
type=OS.unix=chr-1/3; device\r\n\
size=9; untyped\r\n";
        let (entries, counters, residual) = parse_all(input, &limits);
        assert!(!residual);
        assert_eq!(counters.self_references, 2);
        assert_eq!(counters.entries, 7);
        assert_eq!(counters.client_skipped() + counters.unrepresentable(), 0);
        assert_eq!(name(&entries[0]), b"name with spaces.txt");
        assert_eq!(entries[0].kind, BrowserEntryKind::File);
        assert_eq!(entries[0].size, Some(1234));
        assert_eq!(
            entries[0].modified,
            Some(BrowserModifiedTime {
                unix_seconds: 1_793_268_672,
                nanoseconds: 500_000_000,
                precision: BrowserTimePrecision::Milliseconds,
            })
        );
        assert_eq!(
            entries[0].identity,
            Some(NativeObjectIdentity::ConnectionScoped {
                incarnation: INCARNATION,
                value: b"801g2".to_vec(),
            })
        );
        assert_eq!(entries[1].kind, BrowserEntryKind::Directory);
        assert_eq!(name(&entries[1]), b"sub;dir");
        assert_eq!(entries[1].size, None, "a directory size is not a length");
        assert_eq!(name(&entries[2]), b"\xe9\xff raw");
        assert_eq!(counters.non_utf8_names, 1);
        assert_eq!(entries[3].kind, BrowserEntryKind::Symlink);
        assert_eq!(name(&entries[4]), b" leading-space.txt");
        assert_eq!(entries[5].kind, BrowserEntryKind::Unsupported);
        assert_eq!(counters.unsupported_types, 1);
        assert_eq!(entries[6].kind, BrowserEntryKind::Unknown);
        assert!(entries.iter().all(|entry| entry.key.comparator
            == BrowserComparator::NoGlobalOrder
            && entry.key.facet == BrowserFacet::Name));
    }

    #[test]
    fn counts_malformed_and_unrepresentable_lines_instead_of_dropping_them() {
        let limits = FtpProtocolLimits {
            mlsd_facts: 3,
            name_bytes: 8,
            ..FtpProtocolLimits::prototype()
        };
        let input = b"type=file;size=1; bare-lf\n\
type=file;size=1;nospace\r\n\
type=file; \r\n\
type=file; much-too-long-name\r\n\
a=1;b=2;c=3;d=4; facts\r\n\
type=file;size=x;modify=2026; badsize\r\n\
type=file; a/b\r\n\
type=file;noequals; x\r\n\
type=file; tail-without-crlf";
        let (entries, counters, residual) = parse_all(input, &limits);
        assert!(residual, "an unterminated final line stays visible");
        assert_eq!(counters.bare_lf_lines, 1);
        assert_eq!(counters.no_separator, 1);
        assert_eq!(counters.empty_names, 1);
        assert_eq!(counters.too_many_facts, 1);
        assert_eq!(counters.malformed_facts, 1);
        assert_eq!(counters.long_names, 1);
        assert_eq!(counters.slash_or_nul_names, 1);
        assert_eq!(counters.client_skipped(), 5);
        assert_eq!(counters.unrepresentable(), 2);
        assert_eq!(entries.len(), 1);
        assert_eq!(counters.bad_fact_values, 1);
        assert_eq!((entries[0].size, entries[0].modified.clone()), (None, None));
    }

    #[test]
    fn oversized_line_is_skipped_without_buffer_growth() {
        let limits = FtpProtocolLimits {
            mlsd_line_bytes: 64,
            name_bytes: 32,
            data_buffer_bytes: 128,
            ..FtpProtocolLimits::prototype()
        };
        let mut input = b"type=file; ok-1\r\n".to_vec();
        input.extend_from_slice(b"type=file; ");
        input.extend(std::iter::repeat_n(b'x', 100_000));
        input.extend_from_slice(b"\r\ntype=file; ok-2\r\n");
        let (entries, counters, residual) = parse_all(&input, &limits);
        assert!(!residual);
        assert_eq!(counters.oversized_lines, 1);
        let names: Vec<&[u8]> = entries.iter().map(name).collect();
        assert_eq!(names, vec![&b"ok-1"[..], &b"ok-2"[..]]);
    }

    #[test]
    fn a_fill_never_reads_beyond_its_quote() {
        let limits = FtpProtocolLimits::prototype();
        let mut splitter = LineSplitter::new(&limits);
        let input = vec![b'x'; 10_000];
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        runtime.block_on(async {
            let mut io = input.as_slice();
            assert_eq!(splitter.fill(&mut io, 7).await.unwrap(), 7);
            assert_eq!(splitter.fill(&mut io, 4_096).await.unwrap(), 4_096);
            // A zero quote still makes progress instead of looking like EOF.
            assert_eq!(splitter.fill(&mut io, 0).await.unwrap(), 1);
        });
        assert_eq!(splitter.bytes_read, 4_104);
    }

    #[test]
    fn modify_facts_are_strict_utc_calendar_times() {
        let seconds = |value: &[u8]| parse_modify(value).map(|time| time.unix_seconds);
        assert_eq!(seconds(b"19700101000000"), Some(0));
        assert_eq!(seconds(b"20000301000000"), Some(951_868_800));
        assert_eq!(seconds(b"20240229235959"), Some(1_709_251_199));
        let nanos = parse_modify(b"20261029101112.123456789").unwrap();
        assert_eq!(nanos.nanoseconds, 123_456_789);
        assert_eq!(nanos.precision, BrowserTimePrecision::Nanoseconds);
        for invalid in [
            &b"20230229000000"[..],
            b"20261329000000",
            b"20261029246000",
            b"2026102910111",
            b"20261029101112.",
            b"20261029101112.1234567890",
            b"2026102910111x",
        ] {
            assert_eq!(parse_modify(invalid), None, "{invalid:?}");
        }
    }
}
