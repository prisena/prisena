//! Original-P metadata/source recipe only. No body, record, delete datum or rows.
use super::{
    logical_schema::{self, Error},
    ranges::{Control, HeldRange, Permit, ReadError, ReadState},
    read_allocation::ReadAllocation,
    scan::Values,
};
use crate::{HudiSession, cow_capture::mor::FrozenMorCandidate, timeline_capture};
use prisena_hudi::{
    commit::{self, mor as commit_mor},
    log_framing::{self, ranges as metadata_ranges},
    mor_parquet_declarations::{self as declarations, metadata},
    timeline::{
        self, InstantAction, InstantDeclaration, InstantState, TimelineNameDeclaration,
        TimelineProfile,
    },
};
use prisena_parquet_admission::physical::{
    PhysicalControl, PhysicalOptions, RangeLimits, prepare_ranges_with_options,
};
use prisena_plugin_sdk::{local_table::TableMemberId, query_funding::PlanningLease};
use std::{alloc::Layout, cell::RefCell, ops::Range};

#[derive(Clone, Copy, Debug)]
pub(super) struct Source {
    pub member: TableMemberId,
    pub physical_ordinal: usize,
    pub observed_length: u64,
}
pub(super) struct Slice {
    pub base: Source,
    pub logs: Range<usize>,
    pub block: Option<usize>,
}
pub(super) struct Log {
    pub source: Source,
    metadata: metadata_ranges::OwnedMetadata,
    _original: PlanningLease,
}
impl Log {
    pub(super) fn metadata(&self) -> &metadata_ranges::OwnedMetadata {
        &self.metadata
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    Parquet,
    DedicatedDelete,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Operation {
    Upsert,
    Insert,
    UpsertPrepped,
    DeletePrepped,
}
impl Operation {
    pub(super) fn permits_kind(self, kind: Kind) -> bool {
        matches!(
            (self, kind),
            (
                Self::Upsert | Self::Insert | Self::UpsertPrepped,
                Kind::Parquet
            ) | (Self::DeletePrepped, Kind::DedicatedDelete)
        )
    }
}
fn operation_literal(raw: &str) -> Option<Operation> {
    match raw {
        "UPSERT" => Some(Operation::Upsert),
        "INSERT" => Some(Operation::Insert),
        "UPSERT_PREPPED" => Some(Operation::UpsertPrepped),
        "DELETE_PREPPED" => Some(Operation::DeletePrepped),
        _ => None,
    }
}
#[derive(Clone, Debug)]
pub(super) struct Block {
    pub slice: usize,
    pub log: usize,
    pub frame: usize,
    pub kind: Kind,
    pub content: Range<u64>,
    pub schema_header: Option<Range<usize>>,
    pub instant_header: Range<usize>,
    // None only during private collection; every published Plan binds this to
    // the actual completed JSON member before source/schema preparation ends.
    operation: Option<(Operation, TableMemberId)>,
}
#[derive(Clone, Debug)]
pub(super) struct SchemaToken {
    pub member: TableMemberId,
    pub range: Range<usize>,
    pub decoded_len: usize,
}
/// No borrowed fields, Session/Task/runtime/source or self-reference. Every real
/// metadata Vec dies before its own P lease; all native Vecs before slots P.
pub(super) struct Plan {
    pub profile: super::mor_identity::ProfileDeclaration,
    slices: Vec<Slice>,
    logs: Vec<Log>,
    blocks: Vec<Block>,
    latest: SchemaToken,
    _original: PlanningLease,
}
impl Plan {
    pub(super) fn slices(&self) -> &[Slice] {
        &self.slices
    }
    pub(super) fn logs(&self) -> &[Log] {
        &self.logs
    }
    pub(super) fn blocks(&self) -> &[Block] {
        &self.blocks
    }
    pub(super) fn operation(&self, block: usize) -> Option<(Operation, TableMemberId)> {
        self.blocks.get(block)?.operation
    }
    pub(super) fn latest_schema(&self) -> &SchemaToken {
        &self.latest
    }
    pub(super) fn frame(&self, block: usize) -> Option<metadata_ranges::FrameView<'_>> {
        let b = self.blocks.get(block)?;
        self.logs.get(b.log)?.metadata.frame(b.frame)
    }
    pub(super) fn writer_schema(&self, block: usize) -> Option<&[u8]> {
        let b = self.blocks.get(block)?;
        let range = b.schema_header.as_ref()?;
        self.frame(block)?
            .headers()
            .find(|h| h.key() == log_framing::HeaderKey::Schema && &h.value_range() == range)
            .map(|h| h.bytes())
    }
    pub(super) fn partition<'a>(&self, session: &'a HudiSession, slice: usize) -> Option<&'a str> {
        let candidate = session.mor.as_ref()?;
        let source = self.slices.get(slice)?.base;
        let path = &candidate.physical.get(source.physical_ordinal)?.relative;
        Some(path.rsplit_once('/').map_or("", |(partition, _)| partition))
    }
}
fn refused(subject: &'static str) -> Error {
    Error::Refused {
        code: "hudiMorPlanningRefused",
        subject,
    }
}
fn budget() -> Error {
    Error::Refused {
        code: "hudiQueryBudgetExceeded",
        subject: "mor-planning",
    }
}
fn read(e: ReadError) -> Error {
    Error::Read(e)
}
// Extract the exact existing P subdivision from the closed planning control.
// Plan storage cannot retain a W permit; no replacement reservation is made.
fn reserve_planning(control: &mut Control, bytes: usize) -> Result<PlanningLease, Error> {
    match control
        .reserve(u64::try_from(bytes).map_err(|_| budget())?)
        .map_err(read)?
    {
        Permit::Planning { _original } => Ok(_original),
        Permit::Working { .. } => Err(refused("planning-control")),
    }
}
fn layout<T>(n: usize) -> Option<usize> {
    Layout::array::<T>(n).ok().map(|l| l.size())
}
fn count(candidate: &FrozenMorCandidate) -> Result<(usize, usize), Error> {
    let groups = candidate.origins.len();
    let logs = candidate
        .held
        .iter()
        .filter(|h| h.kind == commit_mor::WrittenMemberKind::Log)
        .count();
    if groups == 0
        || groups > declarations::MAX_SLICES
        || logs > declarations::MAX_LOGS
        || candidate.held.len() != groups + logs
    {
        return Err(refused("candidate-count"));
    }
    Ok((groups, logs))
}
fn slots_for(g: usize, l: usize) -> Option<usize> {
    if g == 0 || g > declarations::MAX_SLICES || l > declarations::MAX_LOGS {
        return None;
    }
    layout::<Slice>(g)?
        .checked_add(layout::<Log>(l)?)?
        .checked_add(layout::<Block>(g)?)
}
pub(super) fn slots_quote(candidate: &FrozenMorCandidate) -> Option<usize> {
    let (g, l) = count(candidate).ok()?;
    slots_for(g, l)
}
fn timeline_limits() -> timeline::TimelineLimits {
    timeline::TimelineLimits {
        max_entries: timeline_capture::MAX_ENTRIES,
        max_name_bytes: timeline_capture::MAX_NAME_BYTES,
        max_total_name_bytes: timeline_capture::MAX_NAME_TOTAL,
        ..Default::default()
    }
}
pub(super) fn transient_quote(candidate: &FrozenMorCandidate, entries: usize) -> Option<usize> {
    let (g, l) = count(candidate).ok()?;
    let timeline = timeline::timeline_storage_quote(entries, &timeline_limits())
        .ok()?
        .peak_requested_bytes;
    layout::<&str>(entries)?
        .checked_add(timeline)?
        .checked_add(layout::<InstantDeclaration<'_>>(entries)?)?
        .checked_add(layout::<metadata::Log<'_>>(l)?)?
        .checked_add(layout::<metadata::Slice<'_>>(g)?)
}
/// Same finite declaration limits as source capture; these are numeric policy,
/// not source/record permission and no decoder is duplicated here.
pub(super) fn declaration_limits() -> commit_mor::Limits {
    let mut l = commit_mor::Limits::default();
    l.commit.json.max_input_bytes = timeline_capture::MAX_PAYLOAD_BYTES;
    l.commit.partitions = crate::cow_capture::mor::MAX_GROUPS;
    l.commit.writes = crate::cow_capture::MAX_SELECTED;
    l.logs = crate::cow_capture::MAX_SELECTED;
    l.logs_per_stat = crate::cow_capture::mor::MAX_LOGS;
    l.unadmitted_fields = crate::cow_capture::MAX_SELECTED;
    l
}
fn reserve<T>(n: usize) -> Result<Vec<T>, Error> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| budget())?;
    if v.capacity() != n {
        return Err(budget());
    }
    Ok(v)
}
fn push<T>(v: &mut Vec<T>, value: T) -> Result<(), Error> {
    if v.len() == v.capacity() {
        return Err(budget());
    }
    v.push(value);
    Ok(())
}
struct Work {
    used: usize,
}
impl Work {
    fn step(&mut self, n: usize, c: &mut Control) -> Result<(), Error> {
        self.used = self
            .used
            .checked_add(n)
            .filter(|n| *n <= 16 * 1024 * 1024)
            .ok_or_else(budget)?;
        c.checkpoint().map_err(read)
    }
}
fn path(s: &HudiSession, source: Source) -> Result<(&str, &str), Error> {
    let candidate = s.mor.as_ref().ok_or_else(|| refused("no-candidate"))?;
    let p = &candidate
        .physical
        .get(source.physical_ordinal)
        .ok_or_else(|| refused("physical-ordinal"))?
        .relative;
    Ok(p.rsplit_once('/').unwrap_or(("", p)))
}
fn source(session: &HudiSession, physical: usize) -> Result<Source, Error> {
    let candidate = session
        .mor
        .as_ref()
        .ok_or_else(|| refused("no-candidate"))?;
    let h = candidate
        .held
        .iter()
        .find(|h| h.physical_ordinal == physical)
        .ok_or_else(|| refused("unheld-source"))?;
    let n = session
        .source
        .member_size(h.member)
        .map_err(|_| refused("member-extent"))?;
    if n != h.observed.length {
        return Err(refused("member-extent"));
    }
    Ok(Source {
        member: h.member,
        physical_ordinal: physical,
        observed_length: n,
    })
}
fn range_failure(e: metadata_ranges::Error<ReadError>) -> Error {
    match e {
        metadata_ranges::Error::Interrupted(e) | metadata_ranges::Error::Source(e) => read(e),
        metadata_ranges::Error::Limit(_) | metadata_ranges::Error::Allocation => budget(),
        _ => refused("log-metadata-framing"),
    }
}
fn declaration_failure(e: declarations::Error<ReadError>) -> Error {
    match e {
        declarations::Error::Interrupted(e) | declarations::Error::Visitor(e) => read(e),
        declarations::Error::Limit(_) | declarations::Error::Arithmetic => budget(),
        _ => refused("log-metadata-declaration"),
    }
}
fn commit_failure(e: commit::Error<ReadError>) -> Error {
    match e {
        commit::Error::Interrupted(e)
        | commit::Error::Json(prisena_json::JsonError::Interrupted(e)) => read(e),
        _ => refused("latest-commit-declaration"),
    }
}
struct ProjectionWork {
    used: usize,
}
impl ProjectionWork {
    fn new() -> Self {
        Self { used: 0 }
    }
    fn limits(&self) -> commit_mor::Limits {
        let mut l = declaration_limits();
        let remaining = l.commit.work_steps.saturating_sub(self.used);
        l.commit.work_steps = remaining;
        l.commit.json.max_work_steps = l.commit.json.max_work_steps.min(remaining);
        l
    }
    fn take(&mut self, n: usize) -> Result<(), Error> {
        self.used = self
            .used
            .checked_add(n)
            .filter(|n| *n <= declaration_limits().commit.work_steps)
            .ok_or_else(budget)?;
        Ok(())
    }
}
fn latest_schema(
    scope: &ReadAllocation<ReadState>,
    parsed: &timeline::TimelineNames<'_>,
    control: &mut Control,
    work: &mut ProjectionWork,
) -> Result<SchemaToken, Error> {
    let session = &scope.get().session;
    let candidate = session
        .mor
        .as_ref()
        .ok_or_else(|| refused("no-candidate"))?;
    let entry=parsed.entries().iter().find(|entry|matches!(entry.declaration(),TimelineNameDeclaration::Instant(i) if i.state()==InstantState::Completed && i.action()==InstantAction::DeltaCommit && i.requested().as_str()==candidate.latest_completed)).ok_or_else(||refused("latest-positive-completion"))?;
    let actual = session
        .timeline
        .entries
        .get(entry.source_ordinal())
        .ok_or_else(|| refused("latest-source-ordinal"))?;
    let member = actual.payload.ok_or_else(|| refused("latest-payload"))?;
    let bytes = session
        .source
        .metadata_bytes(member)
        .map_err(|_| refused("latest-payload"))?;
    let limits = work.limits();
    let quote =
        commit_mor::storage_quote::<ReadError>(bytes.len(), &limits).map_err(commit_failure)?;
    let _original = control
        .reserve(quote.peak_requested_bytes as u64)
        .map_err(read)?;
    let decoded = commit_mor::decode(bytes, &candidate.latest_completed, limits, || {
        control.checkpoint()
    })
    .map_err(commit_failure)?;
    work.take(decoded.stats.work_steps)?;
    if !decoded.unadmitted_fields.is_empty() {
        return Err(refused("latest-unadmitted-fields"));
    }
    let commit_mor::Declaration::Value { value, source } = decoded.schema_json else {
        return Err(refused("latest-schema-absent-or-null"));
    };
    if value.decoded_len() == 0 {
        return Err(refused("latest-schema-empty"));
    }
    Ok(SchemaToken {
        member,
        range: source.range,
        decoded_len: value.decoded_len(),
    })
}
fn bind_operation(
    scope: &ReadAllocation<ReadState>,
    parsed: &timeline::TimelineNames<'_>,
    instant: &str,
    kind: Kind,
    control: &mut Control,
    work: &mut ProjectionWork,
) -> Result<(Operation, TableMemberId), Error> {
    let entry=parsed.entries().iter().find(|e|matches!(e.declaration(),TimelineNameDeclaration::Instant(i) if i.state()==InstantState::Completed && i.action()==InstantAction::DeltaCommit && i.requested().as_str()==instant)).ok_or_else(||refused("block-operation-completion"))?;
    let actual = scope
        .get()
        .session
        .timeline
        .entries
        .get(entry.source_ordinal())
        .ok_or_else(|| refused("block-operation-source"))?;
    if !actual.completed {
        return Err(refused("block-operation-state"));
    }
    let member = actual
        .payload
        .ok_or_else(|| refused("block-operation-payload"))?;
    let bytes = scope
        .get()
        .session
        .source
        .metadata_bytes(member)
        .map_err(|_| refused("block-operation-payload"))?;
    let limits = work.limits();
    let quote =
        commit_mor::storage_quote::<ReadError>(bytes.len(), &limits).map_err(commit_failure)?;
    let _original = control
        .reserve(quote.peak_requested_bytes as u64)
        .map_err(read)?;
    let decoded = commit_mor::decode(bytes, instant, limits, || control.checkpoint())
        .map_err(commit_failure)?;
    work.take(decoded.stats.work_steps)?;
    if !decoded.unadmitted_fields.is_empty() {
        return Err(refused("block-operation-unadmitted"));
    }
    let commit_mor::Declaration::Value { value, .. } = decoded.operation else {
        return Err(refused("block-operation-absent-or-null"));
    };
    work.take(value.encoded().len() + 2)?;
    let mut scratch = [0u8; 128];
    let len = value
        .copy_into(&mut scratch, || control.checkpoint())
        .map_err(|e| match e {
            prisena_json::JsonError::Interrupted(e) => read(e),
            _ => refused("block-operation-text"),
        })?;
    let raw = std::str::from_utf8(&scratch[..len]).map_err(|_| refused("block-operation-text"))?;
    let operation = operation_literal(raw).ok_or_else(|| refused("block-operation-profile"))?;
    if !operation.permits_kind(kind) {
        return Err(refused("operation-block-kind"));
    }
    Ok((operation, member))
}
fn compare_log_names(
    session: &HudiSession,
    a: Source,
    b: Source,
    work: &mut Work,
    c: &mut Control,
) -> Result<std::cmp::Ordering, Error> {
    let (_, a) = path(session, a)?;
    let (_, b) = path(session, b)?;
    work.step(
        a.len()
            .checked_add(b.len())
            .and_then(|n| n.checked_mul(8))
            .and_then(|n| n.checked_add(1))
            .ok_or_else(budget)?,
        c,
    )?;
    let Some(declarations::MemberName::Log {
        version: av,
        write_token: at,
        ..
    }) = declarations::member_name(a)
    else {
        return Err(refused("log-name"));
    };
    let Some(declarations::MemberName::Log {
        version: bv,
        write_token: bt,
        ..
    }) = declarations::member_name(b)
    else {
        return Err(refused("log-name"));
    };
    Ok(av.cmp(&bv).then_with(|| at.cmp(bt)))
}
/// Complete P preparation. All reads below are Metadata through original P.
/// The returned schema is the existing real checked value-only Values owner.
/// The closed binder shares its original Guard/settlement with the complete W
/// producer. This function alone creates no body/record/row admission.
pub(super) fn prepare(scope: &ReadAllocation<ReadState>) -> Result<Values, Error> {
    scope.get().begin_mor_planning().map_err(read)?;
    let mut control = Control::planning(scope).map_err(read)?;
    scope
        .get()
        .reads
        .verify_required(&scope.get().session.source, &scope.get().current_job)
        .map_err(|e| read(ReadError::Source(e)))?;
    let session = &scope.get().session;
    let candidate = session
        .mor
        .as_ref()
        .ok_or_else(|| refused("no-candidate"))?;
    let profile =
        super::mor_identity::inspect_profile(&session.inspection, || control.checkpoint())
            .map_err(|e| match e {
                super::mor_identity::Error::Interrupted(e) => read(e),
                _ => refused("legacy-profile"),
            })?
            .declaration;
    if session.timeline.profile != Some(TimelineProfile::Table6Layout1)
        || session.timeline.scope != timeline_capture::Scope::Captured
    {
        return Err(refused("active-profile"));
    }
    let (groups, log_count) = count(candidate)?;
    // These owners are declared before ANY corresponding Vec constructor. On Err
    // or unwind actual partial Vec/metadata payloads drop before their original P.
    let slots_original =
        reserve_planning(&mut control, slots_quote(candidate).ok_or_else(budget)?)?;
    let mut slices = reserve::<Slice>(groups)?;
    let mut logs = reserve::<Log>(log_count)?;
    let mut blocks = reserve::<Block>(groups)?;
    let _transient_original = control
        .reserve(
            u64::try_from(
                transient_quote(candidate, session.timeline.entries.len()).ok_or_else(budget)?,
            )
            .map_err(|_| budget())?,
        )
        .map_err(read)?;
    let mut names = reserve::<&str>(session.timeline.entries.len())?;
    for entry in &session.timeline.entries {
        control.checkpoint().map_err(read)?;
        push(&mut names, entry.name.as_str())?;
    }
    let parsed = timeline::inspect_timeline_names(
        TimelineProfile::Table6Layout1,
        &names,
        &timeline_limits(),
        || control.checkpoint(),
    )
    .map_err(|e| match e {
        timeline::TimelineError::Interrupted(e) => read(e),
        _ => refused("active-names"),
    })?;
    let mut instants = reserve::<InstantDeclaration<'_>>(session.timeline.entries.len())?;
    for e in parsed.entries() {
        if let TimelineNameDeclaration::Instant(i) = e.declaration() {
            push(&mut instants, i)?;
        }
    }
    let usage = metadata_ranges::Usage::default();
    let limits = metadata_ranges::Limits::default();
    let mut work = Work { used: 0 };
    for origin in &candidate.origins {
        work.step(1, &mut control)?;
        let base = source(session, origin.physical_ordinal)?;
        let held = candidate
            .held
            .iter()
            .find(|h| h.physical_ordinal == origin.physical_ordinal)
            .ok_or_else(|| refused("base-member"))?;
        if held.kind != commit_mor::WrittenMemberKind::Base
            || held.base_physical_ordinal != origin.physical_ordinal
        {
            return Err(refused("base-association"));
        }
        let start = logs.len();
        for h in &candidate.held {
            work.step(1, &mut control)?;
            if h.kind != commit_mor::WrittenMemberKind::Log
                || h.base_physical_ordinal != origin.physical_ordinal
            {
                continue;
            }
            let actual = source(session, h.physical_ordinal)?;
            let extent = usize::try_from(actual.observed_length).map_err(|_| budget())?;
            let q = metadata_ranges::storage_quote(extent, &limits).map_err(|_| budget())?;
            let original = reserve_planning(&mut control, q.peak_requested_bytes)?;
            let (source, mut read_control) =
                HeldRange::planning(scope, actual.member).map_err(read)?;
            let metadata = {
                let shared = RefCell::new(&mut read_control);
                metadata_ranges::capture(
                    extent,
                    &limits,
                    &usage,
                    |at, out| source.metadata_into(at, out, &mut shared.borrow_mut()),
                    || shared.borrow_mut().checkpoint(),
                )
                .map_err(range_failure)?
            };
            push(
                &mut logs,
                Log {
                    source: actual,
                    metadata,
                    _original: original,
                },
            )?;
        }
        let end = logs.len();
        // Bounded fallible insertion sort owns no extra allocation. All numeric/log
        // token comparisons and cancellation remain paid by the same native meter.
        for i in start + 1..end {
            let mut at = i;
            while at > start {
                if compare_log_names(
                    session,
                    logs[at - 1].source,
                    logs[at].source,
                    &mut work,
                    &mut control,
                )? != std::cmp::Ordering::Greater
                {
                    break;
                }
                logs.swap(at - 1, at);
                at -= 1;
            }
        }
        push(
            &mut slices,
            Slice {
                base,
                logs: start..end,
                block: None,
            },
        )?;
    }
    if logs.len() != log_count {
        return Err(refused("unassociated-held-log"));
    }
    let mut projection_work = ProjectionWork::new();
    let latest = latest_schema(scope, &parsed, &mut control, &mut projection_work)?;
    {
        let mut views = reserve::<metadata::Log<'_>>(logs.len())?;
        for log in &logs {
            let (_, basename) = path(session, log.source)?;
            push(
                &mut views,
                metadata::Log {
                    source_ordinal: log.source.physical_ordinal,
                    basename,
                    metadata: &log.metadata,
                },
            )?;
        }
        let mut slice_views = reserve::<metadata::Slice<'_>>(slices.len())?;
        for slice in &slices {
            let (partition, basename) = path(session, slice.base)?;
            push(
                &mut slice_views,
                metadata::Slice {
                    partition,
                    base: Some(declarations::Base {
                        source_ordinal: slice.base.physical_ordinal,
                        basename,
                    }),
                    logs: &views[slice.logs.clone()],
                },
            )?;
        }
        let input = metadata::Input {
            profile: TimelineProfile::Table6Layout1,
            instants: &instants,
            slices: &slice_views,
        };
        work.step(
            groups
                .checked_mul(declarations::MAX_LOGS + 8)
                .ok_or_else(budget)?,
            &mut control,
        )?;
        let stats = metadata::visit(
            &input,
            &declarations::Limits::default(),
            || control.checkpoint(),
            |c| {
                let log = logs
                    .iter()
                    .position(|l| l.source.physical_ordinal == c.source_ordinal)
                    .ok_or(ReadError::Member)?;
                let (kind, schema) = match c.kind {
                    metadata::Kind::Parquet { writer_header } => {
                        (Kind::Parquet, Some(writer_header.value_range()))
                    }
                    metadata::Kind::DedicatedDelete { table_header } => {
                        (Kind::DedicatedDelete, table_header.map(|h| h.value_range()))
                    }
                };
                if blocks.len() == blocks.capacity() {
                    return Err(ReadError::Scratch);
                }
                blocks.push(Block {
                    slice: c.slice,
                    log,
                    frame: c.frame_ordinal,
                    kind,
                    content: u64::try_from(c.declared_content_range.start)
                        .map_err(|_| ReadError::Range)?
                        ..u64::try_from(c.declared_content_range.end)
                            .map_err(|_| ReadError::Range)?,
                    schema_header: schema,
                    instant_header: c.instant_header.value_range(),
                    operation: None,
                });
                Ok(())
            },
        )
        .map_err(declaration_failure)?;
        if stats.latest_completed != candidate.latest_completed {
            return Err(refused("latest-metadata-disagreement"));
        }
    }
    for block in &mut blocks {
        let frame = logs
            .get(block.log)
            .and_then(|l| l.metadata.frame(block.frame))
            .ok_or_else(|| refused("block-operation-frame"))?;
        let header = frame
            .headers()
            .find(|h| {
                h.key() == log_framing::HeaderKey::InstantTime
                    && h.value_range() == block.instant_header
            })
            .ok_or_else(|| refused("block-operation-header"))?;
        let instant =
            std::str::from_utf8(header.bytes()).map_err(|_| refused("block-operation-instant"))?;
        block.operation = Some(bind_operation(
            scope,
            &parsed,
            instant,
            block.kind,
            &mut control,
            &mut projection_work,
        )?);
    }
    for (index, block) in blocks.iter().enumerate() {
        let slice = slices
            .get_mut(block.slice)
            .ok_or_else(|| refused("block-slice"))?;
        if slice.block.replace(index).is_some() {
            return Err(refused("multiple-eligible-blocks"));
        }
    }
    let plan = Plan {
        profile,
        slices,
        logs,
        blocks,
        latest,
        _original: slots_original,
    };
    scope.get().install_mor_plan(plan).map_err(read)?;
    physical_schemas(scope)
}
fn physical_failure(e: prisena_parquet_admission::physical::PhysicalError<ReadError>) -> Error {
    use prisena_parquet_admission::{FooterError, physical::PhysicalError};
    match e {
        PhysicalError::Interrupted(e) | PhysicalError::Footer(FooterError::Interrupted(e)) => {
            read(e)
        }
        other => {
            let (code, subject) = super::failure::physical(&other).labels();
            Error::Refused { code, subject }
        }
    }
}
fn physical_schemas(scope: &ReadAllocation<ReadState>) -> Result<Values, Error> {
    let plan = scope.get().mor_plan().map_err(read)?;
    let mut first: Option<Values> = None;
    let mut schema_work = logical_schema::MorWork::new();
    for slice in plan.slices() {
        let (source, mut control) = HeldRange::planning(scope, slice.base.member).map_err(read)?;
        let prepared = prepare_ranges_with_options(
            source,
            (),
            RangeLimits::bounded_columns(),
            PhysicalOptions::hudi_v6_cow(),
            &mut control,
        )
        .map_err(physical_failure)?;
        let values = prepared
            .owned_arrow_schema(&mut control)
            .map_err(physical_failure)?;
        logical_schema::admit_mor_latest(
            scope,
            plan.latest_schema(),
            values.schema(),
            &mut schema_work,
        )?;
        if let Some(expected) = &first {
            control.checkpoint().map_err(read)?;
            if expected.schema().as_ref() != values.schema().as_ref() {
                return Err(refused("base-schema-disagreement"));
            }
        } else {
            first = Some(values);
        }
    }
    let first = first.ok_or_else(|| refused("no-physical-base-schema"))?;
    // Profile types are Metadata admission even for a scan-bypassing SQL plan;
    // no data values are read or synthesized. All other real schemas equal it.
    let mut profile_control = Control::planning(scope).map_err(read)?;
    super::mor_identity::inspect_schema_for(
        plan.profile,
        first.schema().as_ref(),
        super::mor_identity::Limits::default(),
        || profile_control.checkpoint(),
    )
    .map_err(|e| match e {
        super::mor_identity::Error::Interrupted(e) => read(e),
        _ => refused("physical-identity-profile"),
    })?;
    for (index, block) in plan.blocks().iter().enumerate() {
        match block.kind {
            Kind::Parquet => {
                let (source, mut control) =
                    HeldRange::planning_embedded(scope, index).map_err(read)?;
                let prepared = prepare_ranges_with_options(
                    source,
                    (),
                    RangeLimits::bounded_columns(),
                    PhysicalOptions::hudi_v6_cow(),
                    &mut control,
                )
                .map_err(physical_failure)?;
                let values = prepared
                    .owned_arrow_schema(&mut control)
                    .map_err(physical_failure)?;
                control.checkpoint().map_err(read)?;
                if values.schema().as_ref() != first.schema().as_ref() {
                    return Err(refused("log-schema-disagreement"));
                }
                logical_schema::admit_mor_latest(
                    scope,
                    plan.latest_schema(),
                    values.schema(),
                    &mut schema_work,
                )?;
                logical_schema::admit_mor_writer(
                    scope,
                    plan.writer_schema(index)
                        .ok_or_else(|| refused("data-writer-schema"))?,
                    values.schema(),
                    &mut schema_work,
                )?;
            }
            Kind::DedicatedDelete => {
                if let Some(header) = plan.writer_schema(index) {
                    logical_schema::admit_mor_writer(
                        scope,
                        header,
                        first.schema(),
                        &mut schema_work,
                    )?;
                }
            }
        }
    }
    Ok(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_native_slot_quote_has_finite_joint_caps_and_exact_public_layout_sum() {
        let g = declarations::MAX_SLICES;
        let l = declarations::MAX_LOGS;
        assert_eq!(
            slots_for(g, l),
            Some(
                Layout::array::<Slice>(g).unwrap().size()
                    + Layout::array::<Log>(l).unwrap().size()
                    + Layout::array::<Block>(g).unwrap().size()
            )
        );
        // Actual empty-arena constructors only: no fake source/member/Plan.
        let build = || -> Result<_, Error> {
            Ok((
                reserve::<Slice>(g)?,
                reserve::<Log>(l)?,
                reserve::<Block>(g)?,
            ))
        };
        let (out, peak, realloc) = crate::test_alloc::measure(build);
        drop(out.unwrap());
        assert!(peak <= slots_for(g, l).unwrap());
        assert_eq!(realloc, 0);
        assert_eq!(crate::test_alloc::requests(), 3);
        for at in 1..=3 {
            let (out, peak, realloc) = crate::test_alloc::measure_with_failure(at, build);
            assert!(out.is_err());
            assert!(peak <= slots_for(g, l).unwrap());
            assert_eq!(realloc, 0);
        }
        for (g, l) in [
            (0, 0),
            (g + 1, l),
            (g, l + 1),
            (usize::MAX, 0),
            (1, usize::MAX),
        ] {
            assert!(slots_for(g, l).is_none());
        }
    }
    #[test]
    fn operational_plan_contains_only_send_sync_owned_metadata_and_plain_source_indices() {
        fn check<T: Send + Sync>() {}
        check::<Plan>();
        check::<Log>();
    }
    #[test]
    fn completed_operation_kind_gate_is_closed_and_uses_the_shared_json_text_decoder() {
        for raw in ["UPSERT", "INSERT", "UPSERT_PREPPED"] {
            let op = operation_literal(raw).unwrap();
            assert!(op.permits_kind(Kind::Parquet));
            assert!(!op.permits_kind(Kind::DedicatedDelete));
        }
        let op = operation_literal("DELETE_PREPPED").unwrap();
        assert!(op.permits_kind(Kind::DedicatedDelete));
        assert!(!op.permits_kind(Kind::Parquet));
        for raw in ["DELETE", "COMPACT", "UNKNOWN", ""] {
            assert!(operation_literal(raw).is_none());
        }
        let original = br#""DE\u004cETE_PREPPED""#;
        let index = prisena_json::index(original, &Default::default(), || Ok::<_, ()>(())).unwrap();
        let mut out = [0; 128];
        let n = index
            .text(0)
            .unwrap()
            .copy_into(&mut out, || Ok::<_, ()>(()))
            .unwrap();
        assert_eq!(
            operation_literal(std::str::from_utf8(&out[..n]).unwrap()),
            Some(Operation::DeletePrepped)
        );
    }
}
