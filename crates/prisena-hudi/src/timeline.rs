//! Bounded declarations from caller-owned active-timeline directory names.
//!
//! These are filename declarations, not admitted timeline payloads or a Hudi
//! snapshot. No filesystem, calendar conversion, state reduction, sorting,
//! archive loading, file-slice selection or row authority is supplied here.

use std::convert::Infallible;
use std::fmt;
use std::mem::size_of;

pub const MAX_TIMELINE_ENTRIES: usize = 4096;
pub const MAX_TIMELINE_NAME_BYTES: usize = 256;
pub const MAX_TIMELINE_TOTAL_NAME_BYTES: usize = 1024 * 1024;
pub const MAX_INSTANT_TIME_BYTES: usize = 32;
pub const MAX_TIMELINE_WORK_UNITS: u64 = 4 * 1024 * 1024;

/// The supported properties-declared version/layout pairs. Construction does
/// not validate table properties or confer table/source authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimelineProfile {
    Table6Layout1,
    Table8Layout2,
    Table9Layout2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UnsupportedTimelineProfile {
    pub table_version: u32,
    pub layout_version: u32,
}

impl fmt::Display for UnsupportedTimelineProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Unsupported Hudi table version {}/timeline layout {}; supported declaration pairs are 6/1, 8/2 and 9/2",
            self.table_version, self.layout_version
        )
    }
}

impl std::error::Error for UnsupportedTimelineProfile {}

impl TimelineProfile {
    pub fn from_declared_versions(
        table_version: u32,
        layout_version: u32,
    ) -> Result<Self, UnsupportedTimelineProfile> {
        match (table_version, layout_version) {
            (6, 1) => Ok(Self::Table6Layout1),
            (8, 2) => Ok(Self::Table8Layout2),
            (9, 2) => Ok(Self::Table9Layout2),
            _ => Err(UnsupportedTimelineProfile {
                table_version,
                layout_version,
            }),
        }
    }

    pub fn layout_version(self) -> u32 {
        match self {
            Self::Table6Layout1 => 1,
            Self::Table8Layout2 | Self::Table9Layout2 => 2,
        }
    }
}

/// Every ceiling may narrow, including to zero; none may increase.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimelineLimits {
    pub max_entries: usize,
    pub max_name_bytes: usize,
    pub max_total_name_bytes: usize,
    pub max_instant_time_bytes: usize,
    pub max_work_units: u64,
}

impl Default for TimelineLimits {
    fn default() -> Self {
        Self {
            max_entries: MAX_TIMELINE_ENTRIES,
            max_name_bytes: MAX_TIMELINE_NAME_BYTES,
            max_total_name_bytes: MAX_TIMELINE_TOTAL_NAME_BYTES,
            max_instant_time_bytes: MAX_INSTANT_TIME_BYTES,
            max_work_units: MAX_TIMELINE_WORK_UNITS,
        }
    }
}

impl TimelineLimits {
    fn valid(self) -> bool {
        self.max_entries <= MAX_TIMELINE_ENTRIES
            && self.max_name_bytes <= MAX_TIMELINE_NAME_BYTES
            && self.max_total_name_bytes <= MAX_TIMELINE_TOTAL_NAME_BYTES
            && self.max_instant_time_bytes <= MAX_INSTANT_TIME_BYTES
            && self.max_work_units <= MAX_TIMELINE_WORK_UNITS
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimelineLimitAxis {
    Entries,
    NameBytes,
    TotalNameBytes,
    InstantTimeBytes,
    WorkUnits,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimelineNameFailure {
    EmptyBasename,
    /// A basename is evidence only, but refusing path syntax prevents it from
    /// accidentally becoming an unreviewed member reference in a future caller.
    PathSyntax,
    MissingAction,
    InvalidTimestamp,
    CompletionInLayoutOne,
    CompletionOnPending,
    InvalidAction,
    UnsupportedState,
    ExtraComponents,
    AmbiguousLegacyInflight,
}

/// Errors contain indices/offsets rather than an allocated copy of a name.
#[derive(Debug, Eq, PartialEq)]
pub enum TimelineError<E> {
    Interrupted(E),
    InvalidLimits,
    Limit {
        axis: TimelineLimitAxis,
        source_ordinal: Option<usize>,
    },
    Name {
        source_ordinal: usize,
        byte_offset: usize,
        failure: TimelineNameFailure,
    },
    Allocation,
}

impl<E: fmt::Display> fmt::Display for TimelineError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted(error) => write!(f, "Hudi timeline declaration interrupted: {error}"),
            Self::InvalidLimits => f.write_str("Hudi timeline limits exceed a fixed ceiling"),
            Self::Limit {
                axis,
                source_ordinal,
            } => write!(
                f,
                "Hudi timeline {axis:?} limit exceeded at entry {source_ordinal:?}"
            ),
            Self::Name {
                source_ordinal,
                byte_offset,
                failure,
            } => write!(
                f,
                "Hudi timeline entry {source_ordinal}, basename byte {byte_offset}: {failure:?}"
            ),
            Self::Allocation => f.write_str("Hudi timeline bounded allocation failed"),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for TimelineError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Interrupted(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum InstantState {
    Requested,
    Inflight,
    Completed,
}

/// Known action vocabulary is broader than the pinned Rust provider's Action
/// enum. Unknown word tokens remain visible and never match an active extension.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InstantAction<'a> {
    Commit,
    DeltaCommit,
    ReplaceCommit,
    Clean,
    Compaction,
    LogCompaction,
    Clustering,
    Rollback,
    Restore,
    Savepoint,
    Indexing,
    SchemaCommit,
    Unknown(&'a str),
}

impl<'a> InstantAction<'a> {
    pub fn as_str(self) -> &'a str {
        match self {
            Self::Commit => "commit",
            Self::DeltaCommit => "deltacommit",
            Self::ReplaceCommit => "replacecommit",
            Self::Clean => "clean",
            Self::Compaction => "compaction",
            Self::LogCompaction => "logcompaction",
            Self::Clustering => "clustering",
            Self::Rollback => "rollback",
            Self::Restore => "restore",
            Self::Savepoint => "savepoint",
            Self::Indexing => "indexing",
            Self::SchemaCommit => "schemacommit",
            Self::Unknown(raw) => raw,
        }
    }

    /// Official comparator equivalence only; this is not proof that two files
    /// form a valid transition, and is not a row/file-group visibility rule.
    pub fn comparable_action(self, profile: TimelineProfile) -> Self {
        match self {
            Self::Compaction => Self::Commit,
            Self::LogCompaction => Self::DeltaCommit,
            Self::Clustering if profile.layout_version() == 2 => Self::ReplaceCommit,
            other => other,
        }
    }
}

/// Raw numeric transaction identifiers. No calendar/epoch interpretation is
/// made. Hudi compares these strings lexicographically; leading zeros and
/// differing widths survive. A date display needs separately qualified policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct InstantTime<'a>(&'a str);

impl<'a> InstantTime<'a> {
    pub fn as_str(self) -> &'a str {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompletionDeclaration<'a> {
    Pending,
    /// Layout 1 does not encode a completion timestamp in the name. Java's
    /// state-transition mtime is separate source evidence, not requested time.
    LayoutOneNotInName,
    Explicit(InstantTime<'a>),
    /// Java layout 2 derives legacy completion from source mtime, using system
    /// timezone formatting. A name-only parser must not synthesize that value.
    LegacyLayoutTwoModificationTimeRequired,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InstantDeclaration<'a> {
    requested: InstantTime<'a>,
    completion: CompletionDeclaration<'a>,
    action: InstantAction<'a>,
    state: InstantState,
    /// Exact active-extension allowlist match. False includes unknown actions,
    /// noncanonical spellings and unsupported action/state combinations. True
    /// says nothing about payload, source completeness or snapshot validity.
    matches_active_extension: bool,
}

impl<'a> InstantDeclaration<'a> {
    pub fn requested(self) -> InstantTime<'a> {
        self.requested
    }

    pub fn completion(self) -> CompletionDeclaration<'a> {
        self.completion
    }

    pub fn action(self) -> InstantAction<'a> {
        self.action
    }

    pub fn state(self) -> InstantState {
        self.state
    }

    pub fn matches_active_extension(self) -> bool {
        self.matches_active_extension
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimelineNameDeclaration<'a> {
    Instant(InstantDeclaration<'a>),
    /// Retained rather than silently discarded. It is not a Java numeric
    /// instant-name candidate (or is a checksum sidecar); this is no proof that
    /// ignoring the member is safe for snapshot admission.
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimelineNameEntry<'a> {
    source_ordinal: usize,
    basename: &'a str,
    declaration: TimelineNameDeclaration<'a>,
}

impl<'a> TimelineNameEntry<'a> {
    /// Position in the caller's immutable source-entry slice. The caller must
    /// bind this to the captured directory/member witness; no witness is made.
    pub fn source_ordinal(self) -> usize {
        self.source_ordinal
    }

    pub fn basename(self) -> &'a str {
        self.basename
    }

    pub fn declaration(self) -> TimelineNameDeclaration<'a> {
        self.declaration
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimelineStats {
    pub entries: usize,
    pub total_name_bytes: usize,
    pub instant_declarations: usize,
    pub work_units: u64,
}

#[derive(Debug, Eq, PartialEq)]
pub struct TimelineNames<'a> {
    profile: TimelineProfile,
    entries: Vec<TimelineNameEntry<'a>>,
    stats: TimelineStats,
}

impl<'a> TimelineNames<'a> {
    pub fn profile(&self) -> TimelineProfile {
        self.profile
    }

    /// Caller order and every occurrence survive, including duplicate names,
    /// state files, ties and unrecognized members. No snapshot is selected.
    pub fn entries(&self) -> &[TimelineNameEntry<'a>] {
        &self.entries
    }

    pub fn stats(&self) -> TimelineStats {
        self.stats
    }

    pub fn retained_storage_bytes(&self) -> Option<usize> {
        self.entries
            .capacity()
            .checked_mul(size_of::<TimelineNameEntry<'a>>())?
            .checked_add(size_of::<Self>())
    }
}

/// One Vec reservation and the returned shell. Caller-owned names, source
/// witnesses, errors/checkpoints and allocator overhead are separate. This is
/// a requested storage component, not an application payment/Complete claim.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimelineStorageQuote {
    pub entry_slots_bytes: usize,
    pub shell_bytes: usize,
    pub peak_requested_bytes: usize,
}

pub fn timeline_storage_quote(
    entry_count: usize,
    limits: &TimelineLimits,
) -> Result<TimelineStorageQuote, TimelineError<Infallible>> {
    validate_limits(limits)?;
    if entry_count > limits.max_entries {
        return Err(limit(TimelineLimitAxis::Entries, None));
    }
    let entry_slots_bytes = entry_count
        .checked_mul(size_of::<TimelineNameEntry<'_>>())
        .ok_or(TimelineError::Allocation)?;
    let shell_bytes = size_of::<TimelineNames<'_>>();
    let peak_requested_bytes = entry_slots_bytes
        .checked_add(shell_bytes)
        .ok_or(TimelineError::Allocation)?;
    Ok(TimelineStorageQuote {
        entry_slots_bytes,
        shell_bytes,
        peak_requested_bytes,
    })
}

/// Inspect an already captured directory-name slice. No name/source bytes are
/// cloned. Complete name/time validation and the work allowance for both
/// validation and construction precede the sole fallible Vec reservation.
/// Construction replays the same parser over immutable caller names; only
/// caller interruption can invalidate its already validated output prefix.
pub fn inspect_timeline_names<'a, E>(
    profile: TimelineProfile,
    names: &[&'a str],
    limits: &TimelineLimits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<TimelineNames<'a>, TimelineError<E>> {
    validate_limits(limits)?;
    let mut meter = Meter {
        checkpoint,
        work: 0,
        max_work: limits.max_work_units,
    };
    meter.check()?;
    if names.len() > limits.max_entries {
        return Err(limit(TimelineLimitAxis::Entries, None));
    }
    let mut total_name_bytes = 0_usize;
    for (ordinal, name) in names.iter().enumerate() {
        meter.charge(1, ordinal)?;
        if name.len() > limits.max_name_bytes {
            return Err(limit(TimelineLimitAxis::NameBytes, Some(ordinal)));
        }
        total_name_bytes = total_name_bytes
            .checked_add(name.len())
            .filter(|sum| *sum <= limits.max_total_name_bytes)
            .ok_or_else(|| limit(TimelineLimitAxis::TotalNameBytes, Some(ordinal)))?;
        if name.is_empty() {
            return Err(name_error(ordinal, 0, TimelineNameFailure::EmptyBasename));
        }
        if matches!(*name, "." | "..") {
            return Err(name_error(ordinal, 0, TimelineNameFailure::PathSyntax));
        }
        for (offset, byte) in name.bytes().enumerate() {
            meter.charge(1, ordinal)?;
            if matches!(byte, b'/' | b'\\' | 0) {
                return Err(name_error(ordinal, offset, TimelineNameFailure::PathSyntax));
            }
        }
    }
    let validation_start = meter.work;
    let mut instant_declarations = 0;
    for (ordinal, name) in names.iter().copied().enumerate() {
        meter.check()?;
        let declaration = parse_name(profile, name, ordinal, limits, &mut meter)?;
        if matches!(declaration, TimelineNameDeclaration::Instant(_)) {
            instant_declarations += 1;
        }
    }
    // Replaying the deterministic parser needs exactly the measured validation
    // work. Admit that complete allowance before reserving any output slots;
    // an exhausted allowance must not allocate and fail on the next charge.
    let construction_work = meter.work - validation_start;
    if construction_work > meter.max_work - meter.work {
        return Err(limit(TimelineLimitAxis::WorkUnits, None));
    }
    meter.check()?;
    let mut entries = Vec::new();
    entries
        .try_reserve_exact(names.len())
        .map_err(|_| TimelineError::Allocation)?;
    for (ordinal, name) in names.iter().copied().enumerate() {
        meter.check()?;
        let declaration = parse_name(profile, name, ordinal, limits, &mut meter)?;
        // The exact source count was reserved; no growth/reallocation occurs.
        entries.push(TimelineNameEntry {
            source_ordinal: ordinal,
            basename: name,
            declaration,
        });
    }
    meter.check()?;
    Ok(TimelineNames {
        profile,
        entries,
        stats: TimelineStats {
            entries: names.len(),
            total_name_bytes,
            instant_declarations,
            work_units: meter.work,
        },
    })
}

/// One name's declaration, read again without allocating: the same per-name
/// checks and parser [`inspect_timeline_names`] applies to each name of a
/// listing, under `limits`. It applies no listing-wide check (entry count or
/// total name bytes), so it re-reads a name a listing already admitted. An
/// error names source ordinal 0.
pub fn timeline_name_declaration<'a>(
    profile: TimelineProfile,
    name: &'a str,
    limits: &TimelineLimits,
) -> Result<TimelineNameDeclaration<'a>, TimelineError<Infallible>> {
    validate_limits(limits)?;
    let mut meter = Meter {
        checkpoint: || Ok::<(), Infallible>(()),
        work: 0,
        max_work: limits.max_work_units,
    };
    meter.charge(1, 0)?;
    if name.len() > limits.max_name_bytes {
        return Err(limit(TimelineLimitAxis::NameBytes, Some(0)));
    }
    if name.is_empty() {
        return Err(name_error(0, 0, TimelineNameFailure::EmptyBasename));
    }
    if matches!(name, "." | "..") {
        return Err(name_error(0, 0, TimelineNameFailure::PathSyntax));
    }
    for (offset, byte) in name.bytes().enumerate() {
        meter.charge(1, 0)?;
        if matches!(byte, b'/' | b'\\' | 0) {
            return Err(name_error(0, offset, TimelineNameFailure::PathSyntax));
        }
    }
    parse_name(profile, name, 0, limits, &mut meter)
}

fn validate_limits<E>(limits: &TimelineLimits) -> Result<(), TimelineError<E>> {
    if limits.valid() {
        Ok(())
    } else {
        Err(TimelineError::InvalidLimits)
    }
}

fn limit<E>(axis: TimelineLimitAxis, source_ordinal: Option<usize>) -> TimelineError<E> {
    TimelineError::Limit {
        axis,
        source_ordinal,
    }
}

fn name_error<E>(
    source_ordinal: usize,
    byte_offset: usize,
    failure: TimelineNameFailure,
) -> TimelineError<E> {
    TimelineError::Name {
        source_ordinal,
        byte_offset,
        failure,
    }
}

struct Meter<F> {
    checkpoint: F,
    work: u64,
    max_work: u64,
}

impl<E, F: FnMut() -> Result<(), E>> Meter<F> {
    fn check(&mut self) -> Result<(), TimelineError<E>> {
        (self.checkpoint)().map_err(TimelineError::Interrupted)
    }

    fn charge(&mut self, units: u64, ordinal: usize) -> Result<(), TimelineError<E>> {
        for _ in 0..units {
            if self.work == self.max_work {
                return Err(limit(TimelineLimitAxis::WorkUnits, Some(ordinal)));
            }
            self.work += 1;
            if self.work.is_multiple_of(256) {
                self.check()?;
            }
        }
        Ok(())
    }
}

fn parse_name<'a, E>(
    profile: TimelineProfile,
    name: &'a str,
    ordinal: usize,
    limits: &TimelineLimits,
    meter: &mut Meter<impl FnMut() -> Result<(), E>>,
) -> Result<TimelineNameDeclaration<'a>, TimelineError<E>> {
    // Fixed charge covers the bounded token comparisons/branch work below.
    // Every scanned source byte is charged separately. This is an explicit
    // parser work policy, not a CPU-instruction or wall-clock measurement.
    meter.charge(64, ordinal)?;
    if !name.as_bytes()[0].is_ascii_digit() || name.ends_with(".crc") {
        return Ok(TimelineNameDeclaration::Other);
    }
    let mut dots = [0_usize; 2];
    let mut dot_count = 0;
    let mut underscore = None;
    for (offset, byte) in name.bytes().enumerate() {
        meter.charge(1, ordinal)?;
        match byte {
            b'.' => {
                if dot_count == dots.len() {
                    return Err(name_error(
                        ordinal,
                        offset,
                        TimelineNameFailure::ExtraComponents,
                    ));
                }
                dots[dot_count] = offset;
                dot_count += 1;
            }
            b'_' if dot_count == 0 && underscore.replace(offset).is_some() => {
                return Err(name_error(
                    ordinal,
                    offset,
                    TimelineNameFailure::InvalidTimestamp,
                ));
            }
            _ => {}
        }
    }
    if dot_count == 0 {
        return Err(name_error(
            ordinal,
            name.len(),
            TimelineNameFailure::MissingAction,
        ));
    }
    let first_dot = dots[0];
    let action_end = if dot_count == 2 { dots[1] } else { name.len() };
    let action_text = &name[first_dot + 1..action_end];
    if action_text.is_empty() {
        return Err(name_error(
            ordinal,
            first_dot + 1,
            TimelineNameFailure::MissingAction,
        ));
    }
    for (index, byte) in action_text.bytes().enumerate() {
        meter.charge(1, ordinal)?;
        if !byte.is_ascii_alphanumeric() && byte != b'_' {
            return Err(name_error(
                ordinal,
                first_dot + 1 + index,
                TimelineNameFailure::InvalidAction,
            ));
        }
    }
    let state_text = (dot_count == 2).then(|| &name[dots[1] + 1..]);
    let legacy_inflight = action_text == "inflight";
    if legacy_inflight && state_text.is_some() {
        return Err(name_error(
            ordinal,
            first_dot + 1,
            TimelineNameFailure::AmbiguousLegacyInflight,
        ));
    }
    let state = match state_text {
        None if legacy_inflight => InstantState::Inflight,
        None => InstantState::Completed,
        Some(raw) if raw.eq_ignore_ascii_case("requested") => InstantState::Requested,
        Some(raw) if raw.eq_ignore_ascii_case("inflight") => InstantState::Inflight,
        Some(raw) if raw.eq_ignore_ascii_case("completed") => InstantState::Completed,
        Some(_) => {
            return Err(name_error(
                ordinal,
                dots[1] + 1,
                TimelineNameFailure::UnsupportedState,
            ));
        }
    };
    let requested_end = underscore.unwrap_or(first_dot);
    let requested = parse_time(&name[..requested_end], 0, ordinal, limits, meter)?;
    let completion = if let Some(separator) = underscore {
        if profile.layout_version() == 1 {
            return Err(name_error(
                ordinal,
                separator,
                TimelineNameFailure::CompletionInLayoutOne,
            ));
        }
        if state != InstantState::Completed {
            return Err(name_error(
                ordinal,
                separator,
                TimelineNameFailure::CompletionOnPending,
            ));
        }
        CompletionDeclaration::Explicit(parse_time(
            &name[separator + 1..first_dot],
            separator + 1,
            ordinal,
            limits,
            meter,
        )?)
    } else if state != InstantState::Completed {
        CompletionDeclaration::Pending
    } else if profile.layout_version() == 1 {
        CompletionDeclaration::LayoutOneNotInName
    } else {
        CompletionDeclaration::LegacyLayoutTwoModificationTimeRequired
    };
    let action = if legacy_inflight {
        InstantAction::Commit
    } else {
        parse_action(action_text)
    };
    let canonical_state_spelling = match (state, state_text) {
        (InstantState::Completed, None) => true,
        (InstantState::Requested, Some("requested")) => true,
        (InstantState::Inflight, Some("inflight")) => true,
        (InstantState::Inflight, None) => legacy_inflight,
        _ => false,
    };
    let active_combination = match (action, state) {
        (InstantAction::Unknown(_), _) => false,
        (InstantAction::Savepoint, InstantState::Requested) => false,
        (InstantAction::Compaction | InstantAction::LogCompaction, InstantState::Completed) => {
            false
        }
        (InstantAction::Clustering, _) if profile.layout_version() == 1 => false,
        (InstantAction::Clustering, InstantState::Completed) => false,
        (InstantAction::Commit, InstantState::Inflight) => legacy_inflight,
        _ => true,
    };
    Ok(TimelineNameDeclaration::Instant(InstantDeclaration {
        requested,
        completion,
        action,
        state,
        matches_active_extension: canonical_state_spelling && active_combination,
    }))
}

fn parse_time<'a, E>(
    raw: &'a str,
    start: usize,
    ordinal: usize,
    limits: &TimelineLimits,
    meter: &mut Meter<impl FnMut() -> Result<(), E>>,
) -> Result<InstantTime<'a>, TimelineError<E>> {
    if raw.len() > limits.max_instant_time_bytes {
        return Err(limit(TimelineLimitAxis::InstantTimeBytes, Some(ordinal)));
    }
    if raw.is_empty() {
        return Err(name_error(
            ordinal,
            start,
            TimelineNameFailure::InvalidTimestamp,
        ));
    }
    for (index, byte) in raw.bytes().enumerate() {
        meter.charge(1, ordinal)?;
        if !byte.is_ascii_digit() {
            return Err(name_error(
                ordinal,
                start + index,
                TimelineNameFailure::InvalidTimestamp,
            ));
        }
    }
    Ok(InstantTime(raw))
}

fn parse_action(raw: &str) -> InstantAction<'_> {
    match raw {
        "commit" => InstantAction::Commit,
        "deltacommit" => InstantAction::DeltaCommit,
        "replacecommit" => InstantAction::ReplaceCommit,
        "clean" => InstantAction::Clean,
        "compaction" => InstantAction::Compaction,
        "logcompaction" => InstantAction::LogCompaction,
        "clustering" => InstantAction::Clustering,
        "rollback" => InstantAction::Rollback,
        "restore" => InstantAction::Restore,
        "savepoint" => InstantAction::Savepoint,
        "indexing" => InstantAction::Indexing,
        "schemacommit" => InstantAction::SchemaCommit,
        other => InstantAction::Unknown(other),
    }
}

#[cfg(test)]
#[path = "timeline_tests.rs"]
mod tests;
