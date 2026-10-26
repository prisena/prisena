//! Bounded v6 COW declaration selection over caller-provided evidence. No source proof,
//! process token, retained/Query funding, physical reader or row authority.
use crate::{
    PropertiesError, PropertiesLimits,
    commit::{self, Action, Text},
    inspect_properties,
    timeline::{self, InstantAction, InstantState, TimelineNameDeclaration, TimelineProfile},
};
use prisena_json::JsonError;
use std::cmp::Ordering;

pub const ACTIVE_DIRECTORY: &str = ".hoodie";
pub const ARCHIVE_DIRECTORY: &str = ".hoodie/archived";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    File,
    Directory,
}
#[derive(Clone, Copy, Debug)]
pub struct Member<'a> {
    /// Basename in a Namespace; literal relative path in PhysicalInventory.
    pub name: &'a str,
    pub kind: Kind,
    pub bytes: u64,
    /// Caller-held original bytes, required only for completed write metadata.
    pub payload: Option<&'a [u8]>,
}
#[derive(Clone, Copy, Debug)]
pub struct Namespace<'a> {
    pub directory: &'a str,
    pub members: &'a [Member<'a>],
    /// Plain caller declaration; false is not a source-authority proof.
    pub truncated: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct PhysicalInventory<'a> {
    /// Whole table tree, including metadata, directories and data sidecars.
    pub members: &'a [Member<'a>],
    pub truncated: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct Input<'a> {
    pub properties: &'a [u8],
    pub active: Namespace<'a>,
    pub archive: Namespace<'a>,
    pub physical: PhysicalInventory<'a>,
}
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub active_entries: usize,
    pub physical_members: usize,
    pub metadata_bytes: usize,
    pub groups: usize,
    pub writes: usize,
    pub replacements: usize,
    pub work_steps: usize,
    pub path_bytes: usize,
    pub requested_heap_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            active_entries: 128,
            physical_members: 4096,
            metadata_bytes: 256 * 1024,
            groups: 1024,
            writes: 4096,
            replacements: 4096,
            work_steps: 64 * 1024 * 1024,
            path_bytes: 4 * 1024 * 1024,
            requested_heap_bytes: 16 * 1024 * 1024,
        }
    }
}
#[derive(Debug, Eq, PartialEq)]
pub enum Error<E> {
    Interrupted(E),
    Quote(QuoteError),
    Limit(&'static str),
    Unsupported(&'static str),
    Incomplete(&'static str),
    Conflict(&'static str),
    MissingPayload(usize),
    MissingSelected(usize),
    UnexplainedPhysical(usize),
    InvalidPhysical(usize),
    Properties(PropertiesError<E>),
    Timeline(timeline::TimelineError<E>),
    Commit {
        ordinal: usize,
        cause: commit::Error<E>,
    },
    Allocation,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriteAction {
    Commit,
    ReplaceCommit,
}
#[derive(Clone, Debug)]
struct BorrowedTransition<'a> {
    pub instant: &'a str,
    pub action: WriteAction,
    /// Original caller namespace ordinals: requested, inflight, completed.
    pub states: [Option<usize>; 3],
}
impl BorrowedTransition<'_> {
    pub fn completed(&self) -> bool {
        self.states[2].is_some()
    }
}
#[derive(Clone, Debug)]
struct BorrowedSelected<'a> {
    pub partition: Text<'a>,
    pub file_id: Text<'a>,
    pub path: Text<'a>,
    pub instant: &'a str,
    pub active_ordinal: usize,
    pub write_ordinal: usize,
    /// Plain index into exactly the supplied inventory, never a source token.
    pub physical_ordinal: usize,
    pub inventory_bytes: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Disposition {
    Selected,
    NonSelectedCommitted,
    Pending,
}
#[derive(Clone, Copy, Debug)]
pub struct PhysicalBase {
    pub physical_ordinal: usize,
    pub disposition: Disposition,
}
#[derive(Clone, Copy, Debug)]
enum BorrowedSchemaSource<'a> {
    Commit {
        active_ordinal: usize,
        outer_declaration: Option<Text<'a>>,
    },
    NoCompletedWrite {
        create_schema_declared: bool,
    },
}
#[derive(Debug)]
struct BorrowedSelection<'a> {
    /// An actual completed write identifier, not a maximum filename or wall time.
    pub latest: Option<&'a str>,
    pub transitions: Vec<BorrowedTransition<'a>>,
    pub selected: Vec<BorrowedSelected<'a>>,
    pub physical_bases: Vec<PhysicalBase>,
    pub clean_ordinals: Vec<usize>,
    pub schema: BorrowedSchemaSource<'a>,
    pub work_steps: usize,
}
struct Meter<F> {
    check: F,
    used: usize,
    cap: usize,
}
impl<E, F: FnMut() -> Result<(), E>> Meter<F> {
    fn check(&mut self) -> Result<(), Error<E>> {
        (self.check)().map_err(Error::Interrupted)
    }
    fn charge(&mut self, n: usize) -> Result<(), Error<E>> {
        self.used = self
            .used
            .checked_add(n)
            .filter(|n| *n <= self.cap)
            .ok_or(Error::Limit("work"))?;
        self.check()
    }
    fn compare(&mut self, a: &str, b: &str) -> Result<Ordering, Error<E>> {
        self.charge(a.len() + b.len() + 1)?;
        Ok(a.cmp(b))
    }
}
fn reserve<T, E>(n: usize) -> Result<Vec<T>, Error<E>> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| Error::Allocation)?;
    Ok(v)
}
fn push<T, E>(v: &mut Vec<T>, x: T) -> Result<(), Error<E>> {
    if v.len() == v.capacity() {
        return Err(Error::Allocation);
    }
    v.push(x);
    Ok(())
}
fn narrow(l: Limits) -> bool {
    let d = Limits::default();
    [
        (l.active_entries, d.active_entries),
        (l.physical_members, d.physical_members),
        (l.metadata_bytes, d.metadata_bytes),
        (l.groups, d.groups),
        (l.writes, d.writes),
        (l.replacements, d.replacements),
        (l.work_steps, d.work_steps),
        (l.path_bytes, d.path_bytes),
        (l.requested_heap_bytes, d.requested_heap_bytes),
    ]
    .into_iter()
    .all(|(a, b)| a <= b)
}
fn copy_text<'b, E, F: FnMut() -> Result<(), E>>(
    t: Text<'_>,
    out: &'b mut [u8],
    m: &mut Meter<F>,
) -> Result<&'b str, Error<E>> {
    m.charge(t.range().len() + t.decoded_len())?;
    let n = t.copy_into(out, &mut m.check).map_err(|e| match e {
        JsonError::Interrupted(e) => Error::Interrupted(e),
        _ => Error::Conflict("validated text decoder"),
    })?;
    std::str::from_utf8(&out[..n]).map_err(|_| Error::Conflict("validated UTF-8"))
}
fn text_eq<E, F: FnMut() -> Result<(), E>>(
    a: Text<'_>,
    b: Text<'_>,
    m: &mut Meter<F>,
) -> Result<bool, Error<E>> {
    if a.decoded_len() != b.decoded_len() {
        m.charge(1)?;
        return Ok(false);
    }
    let (mut ab, mut bb) = ([0; 4096], [0; 4096]);
    let a = copy_text(a, &mut ab, m)?;
    let b = copy_text(b, &mut bb, m)?;
    Ok(m.compare(a, b)? == Ordering::Equal)
}
fn text_str_eq<E, F: FnMut() -> Result<(), E>>(
    a: Text<'_>,
    b: &str,
    m: &mut Meter<F>,
) -> Result<bool, Error<E>> {
    if a.decoded_len() != b.len() {
        m.charge(1)?;
        return Ok(false);
    }
    let mut ab = [0; 4096];
    let a = copy_text(a, &mut ab, m)?;
    Ok(m.compare(a, b)? == Ordering::Equal)
}
fn same_group<E, F: FnMut() -> Result<(), E>>(
    ap: Text<'_>,
    ai: Text<'_>,
    bp: Text<'_>,
    bi: Text<'_>,
    m: &mut Meter<F>,
) -> Result<bool, Error<E>> {
    Ok(text_eq(ap, bp, m)? && text_eq(ai, bi, m)?)
}
fn neutral_error<E>(e: JsonError<E>, ordinal: usize) -> Error<E> {
    match e {
        JsonError::Interrupted(e) => Error::Interrupted(e),
        cause => Error::Commit {
            ordinal,
            cause: commit::Error::Json(cause),
        },
    }
}
fn source_error<E>(error: PropertiesError<E>) -> Error<E> {
    match error {
        PropertiesError::Interrupted(e) => Error::Interrupted(e),
        cause => Error::Properties(cause),
    }
}
fn exact_path<E, F: FnMut() -> Result<(), E>>(
    s: &str,
    allow_empty: bool,
    m: &mut Meter<F>,
) -> Result<(), Error<E>> {
    if s.len() > 4096 {
        return Err(Error::Limit("path bytes"));
    }
    m.charge(8 * s.len() + 1)?;
    if !commit::safe_relative(s, allow_empty)
        || s.split('/').count() > 32
        || s.split('/').any(|p| p.len() > 255)
    {
        return Err(Error::Conflict("literal relative path"));
    }
    Ok(())
}
fn validate_inventory<E, F: FnMut() -> Result<(), E>>(
    input: Input<'_>,
    l: Limits,
    m: &mut Meter<F>,
) -> Result<(), Error<E>> {
    if input.active.truncated || input.archive.truncated || input.physical.truncated {
        return Err(Error::Incomplete("caller inventory is truncated"));
    }
    if input.active.directory != ACTIVE_DIRECTORY || input.archive.directory != ARCHIVE_DIRECTORY {
        return Err(Error::Unsupported("fixed metadata-relative namespace"));
    }
    if input.active.members.len() > l.active_entries
        || input.physical.members.len() > l.physical_members
    {
        return Err(Error::Limit("inventory count"));
    }
    if !input.archive.members.is_empty() {
        return Err(Error::Unsupported("archived records need admission"));
    }
    for (n, a) in input.physical.members.iter().enumerate() {
        exact_path(a.name, false, m)?;
        for b in &input.physical.members[..n] {
            if m.compare(a.name, b.name)? == Ordering::Equal {
                return Err(Error::Conflict("duplicate physical spelling"));
            }
        }
    }
    for (n, a) in input.active.members.iter().enumerate() {
        if a.name.len() > 255 || a.name.contains('/') {
            return Err(Error::InvalidPhysical(n));
        }
        exact_path(a.name, false, m)?;
        for b in &input.active.members[..n] {
            if m.compare(a.name, b.name)? == Ordering::Equal {
                return Err(Error::Conflict("duplicate active name"));
            }
        }
        let mut found = false;
        for p in input.physical.members {
            m.charge(p.name.len() + a.name.len() + ACTIVE_DIRECTORY.len() + 1)?;
            if p.name.strip_prefix(".hoodie/") == Some(a.name) {
                if p.kind != a.kind || p.bytes != a.bytes {
                    return Err(Error::Conflict("namespace/inventory witness declarations"));
                }
                found = true;
            }
        }
        if !found {
            return Err(Error::Incomplete(
                "active member absent from whole inventory",
            ));
        }
        if let Some(bytes) = a.payload
            && bytes.len() as u64 != a.bytes
        {
            return Err(Error::Conflict("payload extent declaration"));
        }
    }
    let mut archive_directory = false;
    let mut properties_member = false;
    for p in input.physical.members {
        m.charge(p.name.len() + 1)?;
        if p.name == ARCHIVE_DIRECTORY && p.kind == Kind::Directory {
            archive_directory = true;
        }
        if let Some(tail) = p.name.strip_prefix(".hoodie/") {
            m.charge(tail.len() + 1)?;
            if !tail.contains('/') {
                let mut matched = false;
                for a in input.active.members {
                    if m.compare(a.name, tail)? == Ordering::Equal {
                        if a.kind != p.kind || a.bytes != p.bytes {
                            return Err(Error::Conflict("active inventory reverse association"));
                        }
                        if a.name == "hoodie.properties" {
                            if a.kind != Kind::File || a.bytes != input.properties.len() as u64 {
                                return Err(Error::Conflict("properties extent association"));
                            }
                            if let Some(bytes) = a.payload {
                                m.charge(bytes.len() + input.properties.len())?;
                                if bytes != input.properties {
                                    return Err(Error::Conflict("properties byte association"));
                                }
                            }
                            properties_member = true;
                        }
                        matched = true;
                        break;
                    }
                }
                if !matched {
                    return Err(Error::Incomplete("immediate metadata member omitted"));
                }
            }
        }
    }
    if !properties_member {
        return Err(Error::Incomplete("properties member observation required"));
    }
    if !archive_directory {
        return Err(Error::Incomplete("archive directory observation required"));
    }
    for p in input.physical.members {
        m.charge(p.name.len() + 1)?;
        if p.name.starts_with(".hoodie/archived/") {
            return Err(Error::Unsupported("nonempty archive namespace"));
        }
    }
    Ok(())
}
fn harmless_other(name: &str, kind: Kind) -> bool {
    match kind {
        Kind::Directory => matches!(name, ".aux" | ".schema" | ".temp" | "archived" | "metadata"),
        Kind::File => matches!(name, "hoodie.properties" | ".DS_Store") || name.ends_with(".crc"),
    }
}
fn transition_group<'a, E, F: FnMut() -> Result<(), E>>(
    v: &mut Vec<BorrowedTransition<'a>>,
    instant: &'a str,
    action: WriteAction,
    state: InstantState,
    ordinal: usize,
    l: Limits,
    m: &mut Meter<F>,
) -> Result<(), Error<E>> {
    let slot = match state {
        InstantState::Requested => 0,
        InstantState::Inflight => 1,
        InstantState::Completed => 2,
    };
    for group in v.iter_mut() {
        if m.compare(group.instant, instant)? == Ordering::Equal {
            if group.action != action {
                return Err(Error::Conflict(
                    "same requested instant has distinct write actions",
                ));
            }
            if group.states[slot].replace(ordinal).is_some() {
                return Err(Error::Conflict("duplicate transition state"));
            }
            return Ok(());
        }
    }
    if v.len() >= l.groups {
        return Err(Error::Limit("transition groups"));
    }
    let mut states = [None; 3];
    states[slot] = Some(ordinal);
    push(
        v,
        BorrowedTransition {
            instant,
            action,
            states,
        },
    )
}
#[derive(Clone)]
struct KnownWrite<'a> {
    write: commit::WriteDeclaration<'a>,
    instant: &'a str,
    active_ordinal: usize,
    write_ordinal: usize,
}
fn find_group<E, F: FnMut() -> Result<(), E>>(
    state: &[KnownWrite<'_>],
    p: Text<'_>,
    id: Text<'_>,
    m: &mut Meter<F>,
) -> Result<Option<usize>, Error<E>> {
    for (n, old) in state.iter().enumerate() {
        if same_group(old.write.partition, old.write.file_id, p, id, m)? {
            return Ok(Some(n));
        }
    }
    Ok(None)
}
fn base_parts<'a, E, F: FnMut() -> Result<(), E>>(
    path: &'a str,
    m: &mut Meter<F>,
) -> Result<(&'a str, &'a str, &'a str), Error<E>> {
    m.charge(4 * path.len() + 1)?;
    let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
    let mut p = name.split('_');
    let id = p.next().unwrap_or("");
    let token = p.next().unwrap_or("");
    let suffix = p.next().unwrap_or("");
    let instant = suffix
        .strip_suffix(".parquet")
        .ok_or(Error::Conflict("base extension"))?;
    if p.next().is_some()
        || id.is_empty()
        || token.is_empty()
        || instant.is_empty()
        || instant.len() > 32
        || !instant.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(Error::Conflict("base filename profile"));
    }
    Ok((parent, id, instant))
}
/// Plain semantic result over declared inventories. The caller still owns
/// completeness, captured identity/bytes, no-follow member admission, budgets
/// and final source fences; this function grants no ability to read any path.
fn select_borrowed<'a, E>(
    input: Input<'a>,
    l: Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
    allocation_quote: &AllocationQuote,
) -> Result<BorrowedSelection<'a>, Error<E>> {
    if !narrow(l) {
        return Err(Error::Limit("policy may only narrow"));
    }
    let mut m = Meter {
        check: checkpoint,
        used: 0,
        cap: l.work_steps,
    };
    m.check()?;
    validate_inventory(input, l, &mut m)?;
    let mut metadata = input.properties.len();
    for a in input.active.members {
        if let Some(p) = a.payload {
            metadata = metadata
                .checked_add(p.len())
                .ok_or(Error::Limit("metadata bytes"))?;
        }
    }
    if metadata > l.metadata_bytes {
        return Err(Error::Limit("metadata bytes"));
    }
    let mut pl = PropertiesLimits::default();
    pl.max_work_steps = pl.max_work_steps.min((m.cap - m.used) as u64);
    let properties =
        inspect_properties(input.properties, &pl, &mut m.check).map_err(source_error)?;
    m.charge(properties.stats().work_steps as usize)?;
    m.charge(12 * (properties.stats().decoded_bytes + properties.stats().occurrences))?;
    for (k, v) in [
        ("hoodie.table.version", "6"),
        ("hoodie.timeline.layout.version", "1"),
        ("hoodie.table.type", "COPY_ON_WRITE"),
    ] {
        if properties.get(k) != Some(v) {
            return Err(Error::Unsupported("v6/layout1/Parquet COW declarations"));
        }
    }
    if properties
        .get("hoodie.table.base.file.format")
        .is_some_and(|v| v != "PARQUET")
    {
        return Err(Error::Unsupported("Parquet base format profile"));
    }
    if properties
        .get("hoodie.archivelog.folder")
        .is_some_and(|p| p != "archived")
    {
        return Err(Error::Unsupported("archive location profile"));
    }
    if properties
        .get("hoodie.bootstrap.base.path")
        .is_some_and(|p| !p.is_empty())
    {
        return Err(Error::Unsupported("bootstrap source"));
    }
    match properties.get("hoodie.datasource.write.drop.partition.columns") {
        None | Some("false") => {}
        Some("true") => return Err(Error::Unsupported("dropped partition fields")),
        Some(_) => return Err(Error::Conflict("invalid dropped-partition boolean")),
    }
    let mut names = reserve(input.active.members.len())?;
    for a in input.active.members {
        m.charge(1)?;
        push(&mut names, a.name)?;
    }
    let mut tl = timeline::TimelineLimits {
        max_entries: l.active_entries,
        max_name_bytes: 255,
        max_total_name_bytes: l.active_entries * 255,
        ..Default::default()
    };
    tl.max_work_units = tl.max_work_units.min((m.cap - m.used) as u64);
    let parsed =
        timeline::inspect_timeline_names(TimelineProfile::Table6Layout1, &names, &tl, &mut m.check)
            .map_err(|e| match e {
                timeline::TimelineError::Interrupted(e) => Error::Interrupted(e),
                cause => Error::Timeline(cause),
            })?;
    m.charge(parsed.stats().work_units as usize)?;
    let mut transitions = reserve(l.active_entries.min(l.groups))?;
    let mut clean = reserve(l.active_entries)?;
    for entry in parsed.entries() {
        m.charge(1)?;
        let ordinal = entry.source_ordinal();
        let source = input.active.members[ordinal];
        match entry.declaration() {
            TimelineNameDeclaration::Other => {
                m.charge(source.name.len() + 1)?;
                if !harmless_other(source.name, source.kind) {
                    return Err(Error::Unsupported("unknown active infrastructure"));
                }
            }
            TimelineNameDeclaration::Instant(d) => {
                if source.kind != Kind::File || !d.matches_active_extension() {
                    return Err(Error::Unsupported("noncanonical instant member"));
                }
                match d.action() {
                    InstantAction::Commit | InstantAction::ReplaceCommit => {
                        transition_group(
                            &mut transitions,
                            d.requested().as_str(),
                            if d.action() == InstantAction::Commit {
                                WriteAction::Commit
                            } else {
                                WriteAction::ReplaceCommit
                            },
                            d.state(),
                            ordinal,
                            l,
                            &mut m,
                        )?;
                    }
                    InstantAction::Clean => push(&mut clean, ordinal)?,
                    InstantAction::Rollback | InstantAction::Restore => {
                        return Err(Error::Unsupported("rollback/restore control semantics"));
                    }
                    _ => return Err(Error::Unsupported("non-COW or unqualified action")),
                }
            }
        }
    }
    // Allocation-free insertion sort with explicit bounded comparison/move work.
    for i in 1..transitions.len() {
        let mut at = i;
        while at > 0
            && m.compare(transitions[at - 1].instant, transitions[at].instant)? == Ordering::Greater
        {
            m.charge(1)?;
            transitions.swap(at - 1, at);
            at -= 1;
        }
    }
    let mut state: Vec<KnownWrite<'a>> = reserve(l.groups)?;
    let mut catalog: Vec<KnownWrite<'a>> = reserve(l.writes)?;
    let mut replacement_count = 0usize;
    let mut latest = None;
    let mut schema = BorrowedSchemaSource::NoCompletedWrite {
        create_schema_declared: properties.get("hoodie.table.create.schema").is_some(),
    };
    for group in &transitions {
        let Some(ordinal) = group.states[2] else {
            continue;
        };
        let member = input.active.members[ordinal];
        let payload = member.payload.ok_or(Error::MissingPayload(ordinal))?;
        let mut cl = commit::Limits::default();
        cl.work_steps = cl.work_steps.min(m.cap - m.used);
        cl.writes = cl.writes.min(l.writes - catalog.len());
        cl.replacements = cl.replacements.min(l.replacements - replacement_count);
        cl.requested_bytes = cl.requested_bytes.min(allocation_quote.commit_peak_bytes);
        let decoded = commit::decode(
            payload,
            if group.action == WriteAction::Commit {
                Action::Commit
            } else {
                Action::ReplaceCommit
            },
            group.instant,
            cl,
            &mut m.check,
        )
        .map_err(|e| match e {
            commit::Error::Interrupted(e) => Error::Interrupted(e),
            commit::Error::Json(e) => neutral_error(e, ordinal),
            cause => Error::Commit { ordinal, cause },
        })?;
        m.charge(decoded.work_steps)?;
        let operation = decoded
            .operation
            .ok_or(Error::Unsupported("operation declaration required"))?;
        let mut obuf = [0; 128];
        let operation = copy_text(operation, &mut obuf, &mut m)?;
        m.charge(operation.len() + 32)?;
        if !matches!(
            (group.action, operation),
            (WriteAction::Commit, "UPSERT")
                | (WriteAction::ReplaceCommit, "INSERT_OVERWRITE_TABLE")
        ) {
            return Err(Error::Unsupported(
                "fixture-qualified write operation profile",
            ));
        }
        // Reuse the neutral index, not another parser, for a COW-incoherent flag.
        let mut key = 1;
        while key < decoded.original.node(0).next {
            m.charge(1)?;
            if text_str_eq(
                decoded.original.text(key).expect("object key"),
                "compacted",
                &mut m,
            )? {
                let value = decoded.original.node(key + 1);
                m.charge(value.end - value.start)?;
                if &decoded.original.bytes()[value.start..value.end] != b"false" {
                    return Err(Error::Unsupported("compacted metadata profile"));
                }
            }
            key = decoded.original.node(key + 1).next;
        }
        if decoded.writes.len() > l.writes - catalog.len() {
            return Err(Error::Limit("aggregate writes"));
        }
        replacement_count = replacement_count
            .checked_add(decoded.replacements.len())
            .filter(|n| *n <= l.replacements)
            .ok_or(Error::Limit("aggregate replacements"))?;
        for r in &decoded.replacements {
            let index = find_group(&state, r.partition, r.file_id, &mut m)?
                .ok_or(Error::Incomplete("replacement group has no active origin"))?;
            m.charge(state.len() - index)?;
            state.remove(index);
        }
        for (write_ordinal, w) in decoded.writes.into_iter().enumerate() {
            let current = find_group(&state, w.partition, w.file_id, &mut m)?;
            if let Some(old) = current
                && m.compare(state[old].instant, group.instant)? == Ordering::Equal
            {
                return Err(Error::Conflict("same group/instant writes"));
            }
            let mut pbuf = [0; 32];
            if let Some(previous) = w.previous_commit {
                let previous = copy_text(previous, &mut pbuf, &mut m)?;
                if previous != "null" {
                    let old = current
                        .ok_or(Error::Incomplete("predecessor has no current active group"))?;
                    if m.compare(state[old].instant, previous)? != Ordering::Equal {
                        return Err(Error::Incomplete("predecessor chain"));
                    }
                } else if current.is_some() {
                    return Err(Error::Conflict("initial write overwrites existing group"));
                }
            } else if current.is_some() {
                return Err(Error::Incomplete("missing predecessor declaration"));
            }
            let known = KnownWrite {
                write: w,
                instant: group.instant,
                active_ordinal: ordinal,
                write_ordinal,
            };
            push(&mut catalog, known.clone())?;
            if let Some(old) = current {
                state[old] = known
            } else {
                if state.len() >= l.groups {
                    return Err(Error::Limit("current groups"));
                }
                push(&mut state, known)?;
            }
        }
        latest = Some(group.instant);
        schema = BorrowedSchemaSource::Commit {
            active_ordinal: ordinal,
            outer_declaration: decoded.schema_json,
        };
    }
    let mut selected = reserve(state.len())?;
    for known in &state {
        let mut found = None;
        for (n, p) in input.physical.members.iter().enumerate() {
            m.charge(1)?;
            if p.kind == Kind::File && text_str_eq(known.write.path, p.name, &mut m)? {
                if known
                    .write
                    .declared_file_bytes
                    .is_some_and(|bytes| bytes != p.bytes)
                {
                    return Err(Error::Conflict("selected size declaration"));
                }
                found = Some(n);
                break;
            }
        }
        let physical_ordinal = found.ok_or(Error::MissingSelected(known.active_ordinal))?;
        push(
            &mut selected,
            BorrowedSelected {
                partition: known.write.partition,
                file_id: known.write.file_id,
                path: known.write.path,
                instant: known.instant,
                active_ordinal: known.active_ordinal,
                write_ordinal: known.write_ordinal,
                physical_ordinal,
                inventory_bytes: input.physical.members[physical_ordinal].bytes,
            },
        )?;
    }
    // Deterministic output follows complete inventory path order, not map order.
    for i in 1..selected.len() {
        let mut at = i;
        while at > 0
            && m.compare(
                input.physical.members[selected[at - 1].physical_ordinal].name,
                input.physical.members[selected[at].physical_ordinal].name,
            )? == Ordering::Greater
        {
            m.charge(1)?;
            selected.swap(at - 1, at);
            at -= 1;
        }
    }
    let mut physical_bases = reserve(input.physical.members.len())?;
    for (n, p) in input.physical.members.iter().enumerate() {
        m.charge(8 * p.name.len() + 1)?;
        if p.kind == Kind::Directory || p.name.starts_with(".hoodie/") {
            continue;
        }
        let name = p.name.rsplit('/').next().unwrap_or("");
        m.charge(4 * name.len() + 1)?;
        if matches!(name, ".DS_Store" | ".hoodie_partition_metadata") || name.ends_with(".crc") {
            continue;
        }
        if name.contains(".log.") {
            return Err(Error::Unsupported("MOR log member"));
        }
        if !name.ends_with(".parquet") {
            return Err(Error::InvalidPhysical(n));
        }
        let (_, _, instant) = base_parts(p.name, &mut m)?;
        let mut matched = None;
        for known in &catalog {
            if text_str_eq(known.write.path, p.name, &mut m)? {
                if known
                    .write
                    .declared_file_bytes
                    .is_some_and(|bytes| bytes != p.bytes)
                {
                    return Err(Error::Conflict("physical size declaration"));
                }
                m.charge(selected.len())?;
                matched = Some(if selected.iter().any(|s| s.physical_ordinal == n) {
                    Disposition::Selected
                } else {
                    Disposition::NonSelectedCommitted
                });
                break;
            }
        }
        let disposition = match matched {
            Some(d) => d,
            None => {
                let mut pending = false;
                for g in &transitions {
                    if !g.completed() && m.compare(g.instant, instant)? == Ordering::Equal {
                        pending = true;
                        break;
                    }
                }
                if !pending {
                    return Err(Error::UnexplainedPhysical(n));
                }
                Disposition::Pending
            }
        };
        push(
            &mut physical_bases,
            PhysicalBase {
                physical_ordinal: n,
                disposition,
            },
        )?;
    }
    m.check()?;
    Ok(BorrowedSelection {
        latest,
        transitions,
        selected,
        physical_bases,
        clean_ordinals: clean,
        schema,
        work_steps: m.used,
    })
}

/// Pure refusal from shape/Layout admission. No diagnostic/String is built.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QuoteError {
    Policy,
    Count(&'static str),
    Bytes(&'static str),
    Arithmetic,
    Leaf(&'static str),
    RequestedHeap,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AllocationQuote {
    /// All configured/supplied borrowed constructor families + one commit peak.
    pub constructor_peak_bytes: usize,
    /// Returned borrowed arrays plus the whole owned arena during conversion.
    pub conversion_peak_bytes: usize,
    pub peak_requested_bytes: usize,
    /// Conservative sum of requests, including every possible commit invocation.
    pub cumulative_requested_bytes: usize,
    pub retained_heap_upper_bytes: usize,
    /// Inline returned shell, not another heap allocation.
    pub result_shell_bytes: usize,
    pub commit_peak_bytes: usize,
}
fn add(a: usize, b: usize) -> Result<usize, QuoteError> {
    a.checked_add(b).ok_or(QuoteError::Arithmetic)
}
fn heap_layout<T>(count: usize) -> Result<usize, QuoteError> {
    std::alloc::Layout::array::<T>(count)
        .map(|l| l.size())
        .map_err(|_| QuoteError::Arithmetic)
}
fn sum(values: &[usize]) -> Result<usize, QuoteError> {
    values.iter().try_fold(0, |n, v| add(n, *v))
}
/// Allocation-free prior bound. It inspects counts/lengths only, before byte
/// comparisons, properties/JSON parsing or construction. This is no payment.
pub fn quote(input: Input<'_>, l: Limits) -> Result<AllocationQuote, QuoteError> {
    if !narrow(l) {
        return Err(QuoteError::Policy);
    }
    let n = input.active.members.len();
    let f = input.physical.members.len();
    if n > l.active_entries {
        return Err(QuoteError::Count("active entries"));
    }
    if f > l.physical_members {
        return Err(QuoteError::Count("physical members"));
    }
    if input.properties.len() > crate::MAX_INPUT_BYTES {
        return Err(QuoteError::Bytes("properties source"));
    }
    let mut metadata = input.properties.len();
    let mut paths = 0usize;
    for p in input.active.members {
        if p.name.len() > 255 {
            return Err(QuoteError::Bytes("active name"));
        }
        paths = add(paths, p.name.len())?;
        if let Some(bytes) = p.payload {
            metadata = add(metadata, bytes.len())?;
        }
    }
    if metadata > l.metadata_bytes {
        return Err(QuoteError::Bytes("aggregate metadata"));
    }
    for p in input.physical.members {
        if p.name.len() > 4096 {
            return Err(QuoteError::Bytes("physical path"));
        }
        paths = add(paths, p.name.len())?;
    }
    if paths > l.path_bytes {
        return Err(QuoteError::Bytes("aggregate paths"));
    }
    let props =
        crate::properties_storage_quote(input.properties.len(), &PropertiesLimits::default())
            .map_err(|_| QuoteError::Leaf("properties"))?
            .peak_requested_bytes;
    let tl = timeline::TimelineLimits {
        max_entries: l.active_entries,
        max_name_bytes: 255,
        max_total_name_bytes: l.active_entries * 255,
        ..Default::default()
    };
    let timeline = timeline::timeline_storage_quote(n, &tl)
        .map_err(|_| QuoteError::Leaf("timeline"))?
        .peak_requested_bytes;
    let mut cl = commit::Limits::default();
    cl.writes = cl.writes.min(l.writes);
    cl.replacements = cl.replacements.min(l.replacements);
    let mut commit_peak = 0usize;
    let mut commits_sum = 0usize;
    // Unknown/pending/property payloads are included conservatively; no grammar
    // or state parser is invoked to make a quote artificially smaller.
    for member in input.active.members {
        if let Some(bytes) = member.payload {
            let q = commit::storage_quote::<std::convert::Infallible>(bytes.len(), &cl)
                .map_err(|_| QuoteError::Leaf("commit"))?
                .peak_requested_bytes;
            commit_peak = commit_peak.max(q);
            commits_sum = add(commits_sum, q)?;
        }
    }
    let transitions = heap_layout::<BorrowedTransition<'_>>(l.active_entries.min(l.groups))?;
    let clean = heap_layout::<usize>(l.active_entries)?;
    let selected = heap_layout::<BorrowedSelected<'_>>(l.groups)?;
    let physical = heap_layout::<PhysicalBase>(f)?;
    let borrowed_return = sum(&[transitions, clean, selected, physical])?;
    let fixed = sum(&[
        props,
        timeline,
        heap_layout::<&str>(n)?,
        borrowed_return,
        heap_layout::<KnownWrite<'_>>(l.groups)?,
        heap_layout::<KnownWrite<'_>>(l.writes)?,
    ])?;
    let owned = sum(&[
        heap_layout::<OwnedTransition>(l.active_entries.min(l.groups))?,
        heap_layout::<OwnedSelected>(l.groups)?,
        physical,
        clean,
    ])?;
    let constructor_peak_bytes = add(fixed, commit_peak)?;
    let conversion_peak_bytes = add(borrowed_return, owned)?;
    let peak_requested_bytes = constructor_peak_bytes.max(conversion_peak_bytes);
    if peak_requested_bytes > l.requested_heap_bytes {
        return Err(QuoteError::RequestedHeap);
    }
    Ok(AllocationQuote {
        constructor_peak_bytes,
        conversion_peak_bytes,
        peak_requested_bytes,
        cumulative_requested_bytes: sum(&[fixed, commits_sum, owned])?,
        retained_heap_upper_bytes: owned,
        result_shell_bytes: std::mem::size_of::<OwnedSelection>(),
        commit_peak_bytes: commit_peak,
    })
}

/// Ordinary locator into a supplied original metadata member, not a source,
/// validation, admission, funding or read capability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TextRange {
    pub active_ordinal: usize,
    pub start: usize,
    pub end: usize,
    pub decoded_len: usize,
}
impl TextRange {
    /// Bounds-only projection over caller-chosen input. This does not establish
    /// that this input is the one bound by a native owner.
    pub fn encoded_from<'a>(&self, input: Input<'a>) -> Option<&'a [u8]> {
        input
            .active
            .members
            .get(self.active_ordinal)?
            .payload?
            .get(self.start..self.end)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NameRange {
    pub active_ordinal: usize,
    pub start: usize,
    pub end: usize,
}
impl NameRange {
    pub fn text_from<'a>(&self, input: Input<'a>) -> Option<&'a str> {
        input
            .active
            .members
            .get(self.active_ordinal)?
            .name
            .get(self.start..self.end)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnedInstant {
    bytes: [u8; 32],
    len: u8,
    pub source: NameRange,
}
impl OwnedInstant {
    pub fn as_str(&self) -> &str {
        // Only guarded conversion constructs this fixed ASCII digit buffer.
        std::str::from_utf8(&self.bytes[..self.len as usize]).expect("owned ASCII instant")
    }
}
#[derive(Clone, Debug)]
pub struct OwnedTransition {
    pub instant: OwnedInstant,
    pub action: WriteAction,
    pub states: [Option<usize>; 3],
}
impl OwnedTransition {
    pub fn completed(&self) -> bool {
        self.states[2].is_some()
    }
}
#[derive(Clone, Debug)]
pub struct OwnedSelected {
    pub partition: TextRange,
    pub file_id: TextRange,
    pub path: TextRange,
    pub instant: OwnedInstant,
    pub active_ordinal: usize,
    pub write_ordinal: usize,
    pub physical_ordinal: usize,
    pub inventory_bytes: u64,
}
#[derive(Clone, Copy, Debug)]
pub enum SchemaSource {
    Commit {
        active_ordinal: usize,
        outer_declaration: Option<TextRange>,
    },
    NoCompletedWrite {
        create_schema_declared: bool,
    },
}
/// Owned immutable arrays. It owns no source bytes, read-capable owner, runtime,
/// deadline, borrowed Text or heap String. Native binding/payment is separate.
#[derive(Debug)]
pub struct OwnedSelection {
    latest: Option<OwnedInstant>,
    transitions: Vec<OwnedTransition>,
    selected: Vec<OwnedSelected>,
    physical_bases: Vec<PhysicalBase>,
    clean_ordinals: Vec<usize>,
    schema: SchemaSource,
    work_steps: usize,
    allocation_quote: AllocationQuote,
}
impl OwnedSelection {
    pub fn latest(&self) -> Option<&str> {
        self.latest.as_ref().map(OwnedInstant::as_str)
    }
    pub fn latest_source(&self) -> Option<NameRange> {
        self.latest.map(|i| i.source)
    }
    pub fn transitions(&self) -> &[OwnedTransition] {
        &self.transitions
    }
    pub fn selected(&self) -> &[OwnedSelected] {
        &self.selected
    }
    pub fn physical_bases(&self) -> &[PhysicalBase] {
        &self.physical_bases
    }
    pub fn clean_ordinals(&self) -> &[usize] {
        &self.clean_ordinals
    }
    pub fn schema(&self) -> SchemaSource {
        self.schema
    }
    pub fn work_steps(&self) -> usize {
        self.work_steps
    }
    pub fn allocation_quote(&self) -> AllocationQuote {
        self.allocation_quote
    }
    /// Actual surviving capacities, independently measured. Native shell and
    /// captured source ownership must be added by their actual enclosing owner.
    pub fn retained_heap_bytes(&self) -> Result<usize, QuoteError> {
        sum(&[
            heap_layout::<OwnedTransition>(self.transitions.capacity())?,
            heap_layout::<OwnedSelected>(self.selected.capacity())?,
            heap_layout::<PhysicalBase>(self.physical_bases.capacity())?,
            heap_layout::<usize>(self.clean_ordinals.capacity())?,
        ])
    }
}
fn locator<E, F: FnMut() -> Result<(), E>>(
    input: Input<'_>,
    ordinal: usize,
    t: Text<'_>,
    m: &mut Meter<F>,
) -> Result<TextRange, Error<E>> {
    m.charge(1)?;
    let range = t.range();
    let bytes = input
        .active
        .members
        .get(ordinal)
        .and_then(|p| p.payload)
        .ok_or(Error::Conflict("locator source ordinal"))?;
    let encoded = bytes
        .get(range.clone())
        .ok_or(Error::Conflict("locator source range"))?;
    // Same immutable source slice as the actual decoder; no reparse or detached
    // caller assertion substitutes for this construction association.
    if !std::ptr::eq(encoded, t.encoded()) {
        return Err(Error::Conflict("locator source association"));
    }
    Ok(TextRange {
        active_ordinal: ordinal,
        start: range.start,
        end: range.end,
        decoded_len: t.decoded_len(),
    })
}
fn owned_instant<E, F: FnMut() -> Result<(), E>>(
    input: Input<'_>,
    ordinal: usize,
    instant: &str,
    m: &mut Meter<F>,
) -> Result<OwnedInstant, Error<E>> {
    m.charge(3 * instant.len() + 1)?;
    if instant.is_empty() || instant.len() > 32 || !instant.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Conflict("owned instant profile"));
    }
    let name = input
        .active
        .members
        .get(ordinal)
        .ok_or(Error::Conflict("instant source ordinal"))?
        .name;
    if name.get(..instant.len()) != Some(instant)
        || name.as_bytes().get(instant.len()) != Some(&b'.')
    {
        return Err(Error::Conflict("instant source association"));
    }
    let mut bytes = [0; 32];
    bytes[..instant.len()].copy_from_slice(instant.as_bytes());
    Ok(OwnedInstant {
        bytes,
        len: instant.len() as u8,
        source: NameRange {
            active_ordinal: ordinal,
            start: 0,
            end: instant.len(),
        },
    })
}
fn owned_reserve<T, E>(n: usize, upper: usize) -> Result<Vec<T>, Error<E>> {
    if n > upper {
        return Err(Error::Conflict("owned count"));
    }
    let v = reserve(n)?;
    if v.capacity() > upper {
        return Err(Error::Allocation);
    }
    Ok(v)
}
fn convert<E, F: FnMut() -> Result<(), E>>(
    input: Input<'_>,
    report: BorrowedSelection<'_>,
    l: Limits,
    q: AllocationQuote,
    check: F,
) -> Result<OwnedSelection, Error<E>> {
    let mut m = Meter {
        check,
        used: report.work_steps,
        cap: l.work_steps,
    };
    m.check()?;
    // Complete association/count prevalidation before any owned Vec request.
    if report.transitions.len() > l.active_entries.min(l.groups)
        || report.selected.len() > l.groups
        || report.physical_bases.len() > input.physical.members.len()
        || report.clean_ordinals.len() > l.active_entries
    {
        return Err(Error::Conflict("owned output count"));
    }
    let mut checked_latest = None;
    for g in &report.transitions {
        let ordinal = g.states[2]
            .or(g.states[1])
            .or(g.states[0])
            .ok_or(Error::Conflict("transition without source"))?;
        let instant = owned_instant(input, ordinal, g.instant, &mut m)?;
        for ordinal in g.states.iter().flatten() {
            m.charge(1)?;
            if *ordinal >= input.active.members.len() {
                return Err(Error::Conflict("transition state source"));
            }
        }
        if let Some(t) = report.latest
            && g.completed()
            && m.compare(g.instant, t)? == Ordering::Equal
        {
            checked_latest = Some(instant);
        }
    }
    if report.latest.is_some() && checked_latest.is_none() {
        return Err(Error::Conflict("latest source association"));
    }
    for s in &report.selected {
        m.charge(1)?;
        if s.physical_ordinal >= input.physical.members.len() {
            return Err(Error::Conflict("selected physical ordinal"));
        }
        let _ = owned_instant(input, s.active_ordinal, s.instant, &mut m)?;
        let _ = locator(input, s.active_ordinal, s.partition, &mut m)?;
        let _ = locator(input, s.active_ordinal, s.file_id, &mut m)?;
        let _ = locator(input, s.active_ordinal, s.path, &mut m)?;
    }
    if let BorrowedSchemaSource::Commit {
        active_ordinal,
        outer_declaration: Some(t),
    } = report.schema
    {
        let _ = locator(input, active_ordinal, t, &mut m)?;
    }
    for p in &report.physical_bases {
        m.charge(1)?;
        if p.physical_ordinal >= input.physical.members.len() {
            return Err(Error::Conflict("physical classification ordinal"));
        }
    }
    for n in &report.clean_ordinals {
        m.charge(1)?;
        if *n >= input.active.members.len() {
            return Err(Error::Conflict("clean source ordinal"));
        }
    }
    // The replay performs the same validated association work. Admit its full
    // allowance before the first conversion reservation.
    let preflight = m.used - report.work_steps;
    m.used
        .checked_add(preflight)
        .filter(|n| *n <= l.work_steps)
        .ok_or(Error::Limit("owned replay work"))?;
    m.check()?;
    let mut transitions = owned_reserve(report.transitions.len(), l.active_entries.min(l.groups))?;
    let mut selected = owned_reserve(report.selected.len(), l.groups)?;
    let mut physical_bases =
        owned_reserve(report.physical_bases.len(), input.physical.members.len())?;
    let mut clean_ordinals = owned_reserve(report.clean_ordinals.len(), l.active_entries)?;
    let mut latest = None;
    for g in &report.transitions {
        let ordinal = g.states[2]
            .or(g.states[1])
            .or(g.states[0])
            .ok_or(Error::Conflict("transition without source"))?;
        let instant = owned_instant(input, ordinal, g.instant, &mut m)?;
        for _ in g.states.iter().flatten() {
            m.charge(1)?;
        }
        if let Some(t) = report.latest
            && g.completed()
            && m.compare(g.instant, t)? == Ordering::Equal
        {
            latest = Some(instant);
        }
        push(
            &mut transitions,
            OwnedTransition {
                instant,
                action: g.action,
                states: g.states,
            },
        )?;
    }
    for s in &report.selected {
        m.charge(1)?;
        let instant = owned_instant(input, s.active_ordinal, s.instant, &mut m)?;
        let partition = locator(input, s.active_ordinal, s.partition, &mut m)?;
        let file_id = locator(input, s.active_ordinal, s.file_id, &mut m)?;
        let path = locator(input, s.active_ordinal, s.path, &mut m)?;
        push(
            &mut selected,
            OwnedSelected {
                partition,
                file_id,
                path,
                instant,
                active_ordinal: s.active_ordinal,
                write_ordinal: s.write_ordinal,
                physical_ordinal: s.physical_ordinal,
                inventory_bytes: s.inventory_bytes,
            },
        )?;
    }
    let schema = match report.schema {
        BorrowedSchemaSource::Commit {
            active_ordinal,
            outer_declaration,
        } => SchemaSource::Commit {
            active_ordinal,
            outer_declaration: outer_declaration
                .map(|t| locator(input, active_ordinal, t, &mut m))
                .transpose()?,
        },
        BorrowedSchemaSource::NoCompletedWrite {
            create_schema_declared,
        } => SchemaSource::NoCompletedWrite {
            create_schema_declared,
        },
    };
    for p in &report.physical_bases {
        m.charge(1)?;
        push(&mut physical_bases, *p)?;
    }
    for n in &report.clean_ordinals {
        m.charge(1)?;
        push(&mut clean_ordinals, *n)?;
    }
    m.check()?;
    let output = OwnedSelection {
        latest,
        transitions,
        selected,
        physical_bases,
        clean_ordinals,
        schema,
        work_steps: m.used,
        allocation_quote: q,
    };
    if output.retained_heap_bytes().map_err(Error::Quote)? > q.retained_heap_upper_bytes {
        return Err(Error::Conflict("owned retention audit"));
    }
    Ok(output)
}
/// Recompute pure prior admission, execute the existing borrowed semantics, then
/// convert under its quoted overlap. No caller-supplied quote is trusted.
pub fn select<E>(
    input: Input<'_>,
    l: Limits,
    mut checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<OwnedSelection, Error<E>> {
    let q = quote(input, l).map_err(Error::Quote)?;
    let report = select_borrowed(input, l, &mut checkpoint, &q)?;
    convert(input, report, l, q, &mut checkpoint)
}
