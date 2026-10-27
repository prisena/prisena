//! Finite v6 MOR embedded-Parquet DECLARATIONS over immutable caller inputs.
//!
//! A candidate is raw borrowed content, not checked Parquet/Avro schema, rows,
//! unique keys, a merged snapshot, source completeness, original P/W or payment.
//! Caller supplies ALL captured timeline declarations and ALL relevant file
//! slices/logs, already bound to source members. No I/O or owned index exists.
use crate::{
    log_framing::{BlockType, Frame, Header, HeaderKey, Span},
    timeline::{
        CompletionDeclaration, InstantAction, InstantDeclaration, InstantState, TimelineProfile,
    },
};
use std::{cmp::Ordering, fmt, mem::size_of};

pub const MAX_TIMELINE: usize = 128;
pub const MAX_SLICES: usize = 32;
pub const MAX_LOGS: usize = 64;
pub const MAX_FRAMES: usize = 128;
pub const MAX_LOG_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_TEXT_BYTES: usize = 256 * 1024;
pub const MAX_SCHEMA_BYTES: usize = 32 * 1024;
pub const MAX_TOTAL_SCHEMA_BYTES: usize = 128 * 1024;
pub const MAX_WORK: usize = 16 * 1024 * 1024;
const MAX_BASENAME: usize = 512;
const MAX_PARTITION: usize = 1024;
const MAX_INSTANT: usize = 32;
const QUANTUM: usize = 1024;

/// All fields are ordinary caller declarations, never source witnesses/tokens.
#[derive(Clone, Copy, Debug)]
pub struct Base<'a> {
    pub source_ordinal: usize,
    pub basename: &'a str,
}
#[derive(Clone, Copy, Debug)]
pub struct Log<'a> {
    pub source_ordinal: usize,
    pub basename: &'a str,
    pub bytes: &'a [u8],
    /// Complete output from the frozen format1 framer over EXACT `bytes`.
    /// This layer independently checks original pointer/range/ordinal coverage.
    /// Caller pays/owns this slice and its original backing; no index is made.
    pub frames: &'a [Frame<'a>],
}
#[derive(Clone, Copy, Debug)]
pub struct Slice<'a> {
    pub partition: &'a str,
    pub base: Option<Base<'a>>,
    /// Strict ascending numeric version, then literal write-token order.
    pub logs: &'a [Log<'a>],
}
#[derive(Clone, Copy, Debug)]
pub struct Input<'a> {
    pub profile: TimelineProfile,
    /// All captured instant declarations; source completeness is caller-owned.
    pub instants: &'a [InstantDeclaration<'a>],
    pub slices: &'a [Slice<'a>],
}

/// Every axis can only narrow, including to zero. One call covers ALL slices.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub timeline: usize,
    pub slices: usize,
    pub logs: usize,
    pub frames: usize,
    pub log_bytes: usize,
    pub text_bytes: usize,
    pub schema_bytes: usize,
    pub total_schema_bytes: usize,
    pub work: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            timeline: MAX_TIMELINE,
            slices: MAX_SLICES,
            logs: MAX_LOGS,
            frames: MAX_FRAMES,
            log_bytes: MAX_LOG_BYTES,
            text_bytes: MAX_TEXT_BYTES,
            schema_bytes: MAX_SCHEMA_BYTES,
            total_schema_bytes: MAX_TOTAL_SCHEMA_BYTES,
            work: MAX_WORK,
        }
    }
}
impl Limits {
    fn narrow(self) -> bool {
        let max = Self::default();
        [
            (self.timeline, max.timeline),
            (self.slices, max.slices),
            (self.logs, max.logs),
            (self.frames, max.frames),
            (self.log_bytes, max.log_bytes),
            (self.text_bytes, max.text_bytes),
            (self.schema_bytes, max.schema_bytes),
            (self.total_schema_bytes, max.total_schema_bytes),
            (self.work, max.work),
        ]
        .into_iter()
        .all(|(n, cap)| n <= cap)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Axis {
    Timeline,
    Slices,
    Logs,
    Frames,
    LogBytes,
    TextBytes,
    SchemaBytes,
    TotalSchemaBytes,
    Work,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    Profile,
    NoCompleted,
    TimelineAction,
    TimelineState,
    DuplicateState,
    MissingBase,
    BaseName,
    LogName,
    Partition,
    BaseUncompleted,
    DuplicateSource,
    DuplicateGroup,
    LogSliceMismatch,
    LogOrder,
    EmptyLog,
    FrameCoverage,
    BlockType,
    HeaderProfile,
    MissingInstant,
    MissingSchema,
    InstantSyntax,
    BlockBeforeBase,
    BlockOrder,
    UnresolvedCompletion,
    ParquetEnvelope,
    SchemaChanged,
    MultipleCandidateBlocks,
}
#[derive(Debug, Eq, PartialEq)]
pub enum Error<E> {
    Policy,
    Limit(Axis),
    Unsupported {
        reason: Refusal,
        slice: Option<usize>,
        log: Option<usize>,
        frame: Option<usize>,
    },
    Arithmetic,
    Interrupted(E),
    Visitor(E),
}
impl<E: fmt::Display> fmt::Display for Error<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Policy => f.write_str("MOR declaration limits widen a fixed ceiling"),
            Self::Limit(axis) => write!(f, "MOR declaration {axis:?} limit"),
            Self::Unsupported {
                reason,
                slice,
                log,
                frame,
            } => write!(
                f,
                "Unsupported MOR declaration {reason:?} at slice {slice:?}, log {log:?}, frame {frame:?}"
            ),
            Self::Arithmetic => f.write_str("MOR declaration arithmetic overflow"),
            Self::Interrupted(e) => write!(f, "MOR declaration checkpoint interrupted: {e}"),
            Self::Visitor(e) => write!(f, "MOR declaration visitor refused: {e}"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for Error<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Interrupted(e) | Self::Visitor(e) => Some(e),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StorageQuote {
    pub requested_heap_bytes: usize,
    /// Informative Rust extent only; not a stack/RSS/allocator/payment quote.
    pub inline_candidate_bytes: usize,
    /// Informative Rust extent only. All input/index/backing/callback/E separate.
    pub inline_stats_bytes: usize,
    pub per_call_work_ceiling: usize,
}
pub fn storage_quote(limits: &Limits) -> Result<StorageQuote, Error<std::convert::Infallible>> {
    if !limits.narrow() {
        return Err(Error::Policy);
    }
    Ok(StorageQuote {
        requested_heap_bytes: 0,
        inline_candidate_bytes: size_of::<Candidate<'static>>(),
        inline_stats_bytes: size_of::<Stats<'static>>(),
        per_call_work_ceiling: limits.work,
    })
}
/// Plain original content declaration. Public ordinals are NOT source authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Candidate<'a> {
    pub slice: usize,
    pub source_ordinal: usize,
    pub frame_ordinal: usize,
    pub base_instant: &'a str,
    pub block_instant: &'a str,
    pub writer_schema: Header<'a>,
    pub content: Span<'a>,
}
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub struct Stats<'a> {
    pub latest_completed: &'a str,
    pub completed_instants: usize,
    pub pending_instants: usize,
    pub slices: usize,
    pub logs: usize,
    pub frames: usize,
    pub log_bytes: usize,
    pub text_bytes: usize,
    pub schema_bytes: usize,
    pub candidate_blocks: usize,
    pub pending_blocks: usize,
    pub future_blocks: usize,
    pub validation_work: usize,
    pub visit_work: usize,
    pub actual_work: usize,
}
fn refuse<E>(
    reason: Refusal,
    slice: Option<usize>,
    log: Option<usize>,
    frame: Option<usize>,
) -> Error<E> {
    Error::Unsupported {
        reason,
        slice,
        log,
        frame,
    }
}
fn bound<E>(n: usize, cap: usize, axis: Axis) -> Result<(), Error<E>> {
    if n > cap {
        Err(Error::Limit(axis))
    } else {
        Ok(())
    }
}
fn add<E>(a: usize, b: usize) -> Result<usize, Error<E>> {
    a.checked_add(b).ok_or(Error::Arithmetic)
}
struct Meter<C> {
    used: usize,
    cap: usize,
    check: C,
}
impl<E, C: FnMut() -> Result<(), E>> Meter<C> {
    fn charge(&mut self, n: usize) -> Result<(), Error<E>> {
        bound(add(self.used, n)?, self.cap, Axis::Work)?;
        let mut left = n;
        while left > 0 {
            let part = left.min(QUANTUM);
            self.used += part;
            (self.check)().map_err(Error::Interrupted)?;
            left -= part;
        }
        Ok(())
    }
    fn equal(&mut self, a: &str, b: &str) -> Result<bool, Error<E>> {
        self.charge(add(a.len().min(b.len()), 1)?)?;
        Ok(a == b)
    }
    fn compare(&mut self, a: &str, b: &str) -> Result<Ordering, Error<E>> {
        self.charge(add(a.len().min(b.len()), 1)?)?;
        Ok(a.cmp(b))
    }
}
fn text<E>(stats: &mut Stats<'_>, n: usize, l: &Limits) -> Result<(), Error<E>> {
    stats.text_bytes = add(stats.text_bytes, n)?;
    bound(stats.text_bytes, l.text_bytes, Axis::TextBytes)
}
fn decimal(raw: &str) -> Option<u32> {
    if raw.is_empty() || raw.len() > 10 || (raw.len() > 1 && raw.starts_with('0')) {
        return None;
    }
    let mut n = 0u32;
    for b in raw.bytes() {
        if !b.is_ascii_digit() {
            return None;
        }
        n = n.checked_mul(10)?.checked_add(u32::from(b - b'0'))?;
    }
    Some(n)
}
fn instant(raw: &str) -> bool {
    !raw.is_empty() && raw.len() <= MAX_INSTANT && raw.bytes().all(|b| b.is_ascii_digit())
}
fn file_id(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 256
        && raw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
fn token(raw: &str) -> bool {
    if raw.len() > 32 {
        return false;
    }
    let mut n = 0;
    for part in raw.split('-') {
        if decimal(part).is_none() {
            return false;
        }
        n += 1;
    }
    n == 3
}
/// Finite basename declarations only; no source membership or permission.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemberName<'a> {
    Base {
        file_id: &'a str,
        instant: &'a str,
    },
    Log {
        file_id: &'a str,
        base_instant: &'a str,
        version: u32,
        write_token: &'a str,
    },
}
/// Reuses this module's finite grammar after refusing names over512 UTF-8 bytes.
/// No heap, I/O or checkpoint callback. A caller pays at most eight bounded name
/// scans plus fixed scalar work before calling, and owns whole-input work/counts.
pub fn member_name(raw: &str) -> Option<MemberName<'_>> {
    if raw.len() > MAX_BASENAME {
        return None;
    }
    if raw.starts_with('.') {
        let name = log_name(raw)?;
        Some(MemberName::Log {
            file_id: name.id,
            base_instant: name.instant,
            version: name.version,
            write_token: name.token,
        })
    } else {
        let name = base_name(raw)?;
        Some(MemberName::Base {
            file_id: name.id,
            instant: name.instant,
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct BaseName<'a> {
    pub(crate) id: &'a str,
    pub(crate) instant: &'a str,
}
#[derive(Clone, Copy)]
pub(crate) struct LogName<'a> {
    pub(crate) id: &'a str,
    pub(crate) instant: &'a str,
    pub(crate) version: u32,
    pub(crate) token: &'a str,
}
// Caller prepays eight scans per bounded basename (including decimal/token).
pub(crate) fn base_name(raw: &str) -> Option<BaseName<'_>> {
    let tail = raw.strip_suffix(".parquet")?;
    let (id, tail) = tail.split_once('_')?;
    let (write, time) = tail.split_once('_')?;
    if !file_id(id) || !token(write) || !instant(time) {
        return None;
    }
    Some(BaseName { id, instant: time })
}
pub(crate) fn log_name(raw: &str) -> Option<LogName<'_>> {
    let raw = raw.strip_prefix('.')?;
    let (id, tail) = raw.split_once('_')?;
    let (time, tail) = tail.split_once(".log.")?;
    let (version, write) = tail.split_once('_')?;
    let version = decimal(version)?;
    if !file_id(id) || !instant(time) || version == 0 || !token(write) {
        return None;
    }
    Some(LogName {
        id,
        instant: time,
        version,
        token: write,
    })
}
fn partition(raw: &str) -> bool {
    if raw.is_empty() {
        return true;
    }
    if raw.len() > MAX_PARTITION || raw.bytes().any(|b| b < 32 || b == 127 || b == b'\\') {
        return false;
    }
    let mut depth = 0;
    for part in raw.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return false;
        }
        depth += 1;
    }
    depth <= 8
}
fn preflight<'a, E, C: FnMut() -> Result<(), E>>(
    input: &Input<'a>,
    l: &Limits,
    m: &mut Meter<C>,
) -> Result<Stats<'a>, Error<E>> {
    bound(input.instants.len(), l.timeline, Axis::Timeline)?;
    bound(input.slices.len(), l.slices, Axis::Slices)?;
    if input.slices.is_empty() {
        return Err(refuse(Refusal::MissingBase, None, None, None));
    }
    let mut s = Stats {
        slices: input.slices.len(),
        ..Stats::default()
    };
    for slice in input.slices {
        m.charge(1)?;
        s.logs = add(s.logs, slice.logs.len())?;
        bound(s.logs, l.logs, Axis::Logs)?;
        for log in slice.logs {
            m.charge(1)?;
            s.frames = add(s.frames, log.frames.len())?;
            bound(s.frames, l.frames, Axis::Frames)?;
            s.log_bytes = add(s.log_bytes, log.bytes.len())?;
            bound(s.log_bytes, l.log_bytes, Axis::LogBytes)?;
        }
    }
    Ok(s)
}
fn timeline<'a, E, C: FnMut() -> Result<(), E>>(
    input: &Input<'a>,
    l: &Limits,
    m: &mut Meter<C>,
    s: &mut Stats<'a>,
) -> Result<(), Error<E>> {
    if input.profile != TimelineProfile::Table6Layout1 {
        return Err(refuse(Refusal::Profile, None, None, None));
    }
    let mut latest = None;
    for (i, d) in input.instants.iter().copied().enumerate() {
        m.charge(1)?;
        // Major compaction completes as COMMIT. Filename-only input cannot
        // distinguish it from an ordinary commit: reject ALL commit actions.
        if d.action() != InstantAction::DeltaCommit {
            return Err(refuse(Refusal::TimelineAction, None, None, None));
        }
        if !d.matches_active_extension()
            || !matches!(
                (d.state(), d.completion()),
                (
                    InstantState::Completed,
                    CompletionDeclaration::LayoutOneNotInName
                ) | (
                    InstantState::Requested | InstantState::Inflight,
                    CompletionDeclaration::Pending
                )
            )
        {
            return Err(refuse(Refusal::TimelineState, None, None, None));
        }
        let time = d.requested().as_str();
        text(s, time.len(), l)?;
        m.charge(add(time.len(), 1)?)?;
        if !instant(time) {
            return Err(refuse(Refusal::InstantSyntax, None, None, None));
        }
        let mut completed = d.state() == InstantState::Completed;
        let mut earlier = false;
        for (j, other) in input.instants.iter().copied().enumerate() {
            m.charge(1)?;
            if m.equal(time, other.requested().as_str())? {
                if j < i && other.state() == d.state() {
                    return Err(refuse(Refusal::DuplicateState, None, None, None));
                }
                completed |= other.state() == InstantState::Completed;
                earlier |= j < i;
            }
        }
        if d.state() == InstantState::Completed {
            s.completed_instants = add(s.completed_instants, 1)?;
            if latest.is_none() || m.compare(time, latest.unwrap_or(""))? == Ordering::Greater {
                latest = Some(time);
            }
        } else if !completed && !earlier {
            s.pending_instants = add(s.pending_instants, 1)?;
        }
    }
    s.latest_completed = latest.ok_or_else(|| refuse(Refusal::NoCompleted, None, None, None))?;
    Ok(())
}
#[derive(Clone, Copy, Eq, PartialEq)]
enum Completion {
    Completed,
    Pending,
    Unknown,
}
fn completion<E, C: FnMut() -> Result<(), E>>(
    input: &Input<'_>,
    time: &str,
    m: &mut Meter<C>,
) -> Result<Completion, Error<E>> {
    let mut found = Completion::Unknown;
    for d in input.instants {
        m.charge(1)?;
        if m.equal(time, d.requested().as_str())? {
            if d.state() == InstantState::Completed {
                return Ok(Completion::Completed);
            }
            found = Completion::Pending;
        }
    }
    Ok(found)
}
fn identities<E, C: FnMut() -> Result<(), E>>(
    input: &Input<'_>,
    m: &mut Meter<C>,
) -> Result<(), Error<E>> {
    // At most MAX_SLICES+MAX_LOGS occurrences. All scalar pairs are prepaid;
    // no HashSet, aliases of ordinary ordinals or implicit authority is made.
    for (si, slice) in input.slices.iter().enumerate() {
        let base = slice
            .base
            .ok_or_else(|| refuse(Refusal::MissingBase, Some(si), None, None))?;
        for (sj, other) in input.slices.iter().enumerate() {
            m.charge(1)?;
            if sj < si
                && other
                    .base
                    .is_some_and(|b| b.source_ordinal == base.source_ordinal)
            {
                return Err(refuse(Refusal::DuplicateSource, Some(si), None, None));
            }
            for log in other.logs {
                m.charge(1)?;
                if base.source_ordinal == log.source_ordinal {
                    return Err(refuse(Refusal::DuplicateSource, Some(si), None, None));
                }
            }
        }
        for (li, log) in slice.logs.iter().enumerate() {
            for (sj, other) in input.slices.iter().enumerate() {
                m.charge(1)?;
                for (lj, prior) in other.logs.iter().enumerate() {
                    m.charge(1)?;
                    if (sj < si || (sj == si && lj < li))
                        && log.source_ordinal == prior.source_ordinal
                    {
                        return Err(refuse(Refusal::DuplicateSource, Some(si), Some(li), None));
                    }
                }
            }
        }
    }
    Ok(())
}
fn envelope<E, C: FnMut() -> Result<(), E>>(
    bytes: &[u8],
    m: &mut Meter<C>,
) -> Result<bool, Error<E>> {
    m.charge(13)?;
    if bytes.len() < 12 || &bytes[..4] != b"PAR1" || &bytes[bytes.len() - 4..] != b"PAR1" {
        return Ok(false);
    }
    let end = bytes.len() - 4;
    let n = u32::from_le_bytes([
        bytes[end - 4],
        bytes[end - 3],
        bytes[end - 2],
        bytes[end - 1],
    ]);
    Ok(n > 0 && usize::try_from(n).is_ok_and(|n| n <= bytes.len() - 12))
}
fn pass<'a, E, C, V>(
    input: &Input<'a>,
    l: &Limits,
    m: &mut Meter<C>,
    deliver: bool,
    visitor: &mut V,
) -> Result<Stats<'a>, Error<E>>
where
    C: FnMut() -> Result<(), E>,
    V: FnMut(Candidate<'a>) -> Result<(), E>,
{
    m.charge(1)?;
    let mut s = preflight(input, l, m)?;
    timeline(input, l, m, &mut s)?;
    identities(input, m)?;
    let mut writer_schema: Option<Header<'a>> = None;
    for (si, slice) in input.slices.iter().enumerate() {
        m.charge(1)?;
        bound(slice.partition.len(), MAX_PARTITION, Axis::TextBytes)?;
        text(&mut s, slice.partition.len(), l)?;
        m.charge(add(
            slice
                .partition
                .len()
                .checked_mul(4)
                .ok_or(Error::Arithmetic)?,
            1,
        )?)?;
        if !partition(slice.partition) {
            return Err(refuse(Refusal::Partition, Some(si), None, None));
        }
        let base = slice
            .base
            .ok_or_else(|| refuse(Refusal::MissingBase, Some(si), None, None))?;
        bound(base.basename.len(), MAX_BASENAME, Axis::TextBytes)?;
        text(&mut s, base.basename.len(), l)?;
        m.charge(add(
            base.basename
                .len()
                .checked_mul(8)
                .ok_or(Error::Arithmetic)?,
            1,
        )?)?;
        let base_parts = base_name(base.basename)
            .ok_or_else(|| refuse(Refusal::BaseName, Some(si), None, None))?;
        if completion(input, base_parts.instant, m)? != Completion::Completed {
            return Err(refuse(Refusal::BaseUncompleted, Some(si), None, None));
        }
        for prior in &input.slices[..si] {
            m.charge(1)?;
            let Some(prior_base) = prior.base else {
                return Err(refuse(Refusal::MissingBase, Some(si), None, None));
            };
            m.charge(add(
                prior_base
                    .basename
                    .len()
                    .checked_mul(8)
                    .ok_or(Error::Arithmetic)?,
                1,
            )?)?;
            let Some(prior_parts) = base_name(prior_base.basename) else {
                return Err(refuse(Refusal::BaseName, Some(si), None, None));
            };
            if m.equal(prior.partition, slice.partition)?
                && m.equal(prior_parts.id, base_parts.id)?
            {
                return Err(refuse(Refusal::DuplicateGroup, Some(si), None, None));
            }
        }
        let mut prior_log: Option<LogName<'a>> = None;
        let mut prior_time: Option<&'a str> = None;
        let mut candidates = 0;
        for (li, log) in slice.logs.iter().enumerate() {
            m.charge(1)?;
            bound(log.basename.len(), MAX_BASENAME, Axis::TextBytes)?;
            text(&mut s, log.basename.len(), l)?;
            m.charge(add(
                log.basename.len().checked_mul(8).ok_or(Error::Arithmetic)?,
                1,
            )?)?;
            let parts = log_name(log.basename)
                .ok_or_else(|| refuse(Refusal::LogName, Some(si), Some(li), None))?;
            if !m.equal(parts.id, base_parts.id)? || !m.equal(parts.instant, base_parts.instant)? {
                return Err(refuse(Refusal::LogSliceMismatch, Some(si), Some(li), None));
            }
            if let Some(prior) = prior_log {
                m.charge(1)?;
                if parts.version < prior.version
                    || (parts.version == prior.version
                        && m.compare(parts.token, prior.token)? != Ordering::Greater)
                {
                    return Err(refuse(Refusal::LogOrder, Some(si), Some(li), None));
                }
            }
            prior_log = Some(parts);
            if log.frames.is_empty() {
                return Err(refuse(Refusal::EmptyLog, Some(si), Some(li), None));
            }
            let mut next = 0;
            for (fi, frame) in log.frames.iter().copied().enumerate() {
                m.charge(1)?;
                let wire = frame.wire();
                let range = wire.range();
                if frame.ordinal() != fi
                    || range.start != next
                    || range.end > log.bytes.len()
                    || range.start > range.end
                    || wire.bytes().as_ptr() != log.bytes[range.clone()].as_ptr()
                    || wire.bytes().len() != range.len()
                {
                    return Err(refuse(Refusal::FrameCoverage, Some(si), Some(li), Some(fi)));
                }
                next = range.end;
                if frame.block_type() != BlockType::ParquetData {
                    return Err(refuse(Refusal::BlockType, Some(si), Some(li), Some(fi)));
                }
                for header in frame.headers() {
                    m.charge(1)?;
                    if !matches!(header.key(), HeaderKey::InstantTime | HeaderKey::Schema) {
                        return Err(refuse(Refusal::HeaderProfile, Some(si), Some(li), Some(fi)));
                    }
                }
                m.charge(add(
                    frame
                        .headers()
                        .len()
                        .checked_mul(2)
                        .ok_or(Error::Arithmetic)?,
                    2,
                )?)?;
                let instant_header = frame
                    .header(HeaderKey::InstantTime)
                    .ok_or_else(|| refuse(Refusal::MissingInstant, Some(si), Some(li), Some(fi)))?;
                let schema = frame
                    .header(HeaderKey::Schema)
                    .ok_or_else(|| refuse(Refusal::MissingSchema, Some(si), Some(li), Some(fi)))?;
                let time = instant_header.text();
                bound(time.len(), MAX_INSTANT, Axis::TextBytes)?;
                text(&mut s, time.len(), l)?;
                m.charge(add(time.len(), 1)?)?;
                if !instant(time) {
                    return Err(refuse(Refusal::InstantSyntax, Some(si), Some(li), Some(fi)));
                }
                bound(schema.text().len(), l.schema_bytes, Axis::SchemaBytes)?;
                s.schema_bytes = add(s.schema_bytes, schema.text().len())?;
                bound(s.schema_bytes, l.total_schema_bytes, Axis::TotalSchemaBytes)?;
                text(&mut s, schema.text().len(), l)?;
                if schema.text().is_empty() {
                    return Err(refuse(Refusal::MissingSchema, Some(si), Some(li), Some(fi)));
                }
                if m.compare(time, base_parts.instant)? != Ordering::Greater {
                    return Err(refuse(
                        Refusal::BlockBeforeBase,
                        Some(si),
                        Some(li),
                        Some(fi),
                    ));
                }
                if let Some(prior) = prior_time {
                    if m.compare(time, prior)? == Ordering::Less {
                        // Explicitly narrow profile; no claim that every valid Hudi
                        // multi-writer file has monotone physical instant order.
                        return Err(refuse(Refusal::BlockOrder, Some(si), Some(li), Some(fi)));
                    }
                }
                prior_time = Some(time);
                if !envelope(frame.content().bytes(), m)? {
                    return Err(refuse(
                        Refusal::ParquetEnvelope,
                        Some(si),
                        Some(li),
                        Some(fi),
                    ));
                }
                if m.compare(time, s.latest_completed)? == Ordering::Greater {
                    s.future_blocks = add(s.future_blocks, 1)?;
                    continue;
                }
                match completion(input, time, m)? {
                    Completion::Pending => {
                        s.pending_blocks = add(s.pending_blocks, 1)?;
                        continue;
                    }
                    Completion::Unknown => {
                        return Err(refuse(
                            Refusal::UnresolvedCompletion,
                            Some(si),
                            Some(li),
                            Some(fi),
                        ));
                    }
                    Completion::Completed => {}
                }
                if let Some(first) = writer_schema {
                    if !m.equal(first.text(), schema.text())? {
                        return Err(refuse(Refusal::SchemaChanged, Some(si), Some(li), Some(fi)));
                    }
                } else {
                    writer_schema = Some(schema);
                }
                candidates = add(candidates, 1)?;
                if candidates > 1 {
                    return Err(refuse(
                        Refusal::MultipleCandidateBlocks,
                        Some(si),
                        Some(li),
                        Some(fi),
                    ));
                }
                s.candidate_blocks = add(s.candidate_blocks, 1)?;
                if deliver {
                    m.charge(1)?;
                    visitor(Candidate {
                        slice: si,
                        source_ordinal: log.source_ordinal,
                        frame_ordinal: fi,
                        base_instant: base_parts.instant,
                        block_instant: time,
                        writer_schema: schema,
                        content: frame.content(),
                    })
                    .map_err(Error::Visitor)?;
                }
            }
            if next != log.bytes.len() {
                return Err(refuse(Refusal::FrameCoverage, Some(si), Some(li), None));
            }
        }
    }
    Ok(s)
}
/// Full validation only, no caller output; no heap constructor exists.
pub fn measure<'a, E>(
    input: &Input<'a>,
    l: &Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<Stats<'a>, Error<E>> {
    if !l.narrow() {
        return Err(Error::Policy);
    }
    let mut m = Meter {
        used: 0,
        cap: l.work,
        check: checkpoint,
    };
    (m.check)().map_err(Error::Interrupted)?;
    let mut s = pass(input, l, &mut m, false, &mut |_| Ok(()))?;
    s.validation_work = m.used;
    s.visit_work = add(
        s.validation_work.checked_mul(2).ok_or(Error::Arithmetic)?,
        s.candidate_blocks,
    )?;
    s.actual_work = m.used;
    Ok(s)
}
/// Validate ALL declarations before first output, then replay with the SAME
/// meter. Full replay plus dispatch work is preadmitted before any visitor.
/// Checkpoint/visitor errors preserve E on separate paths; discard any output
/// prefix on Err. Callback work and all original/caller-owned storage separate.
pub fn visit<'a, E>(
    input: &Input<'a>,
    l: &Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
    mut visitor: impl FnMut(Candidate<'a>) -> Result<(), E>,
) -> Result<Stats<'a>, Error<E>> {
    if !l.narrow() {
        return Err(Error::Policy);
    }
    let mut m = Meter {
        used: 0,
        cap: l.work,
        check: checkpoint,
    };
    (m.check)().map_err(Error::Interrupted)?;
    let first = pass(input, l, &mut m, false, &mut visitor)?;
    let validation = m.used;
    let needed = add(validation, first.candidate_blocks)?;
    bound(add(m.used, needed)?, l.work, Axis::Work)?;
    let mut second = pass(input, l, &mut m, true, &mut visitor)?;
    second.validation_work = validation;
    second.visit_work = m.used;
    second.actual_work = m.used;
    Ok(second)
}
#[cfg(test)]
#[path = "mor_parquet_declarations_tests.rs"]
mod tests;
