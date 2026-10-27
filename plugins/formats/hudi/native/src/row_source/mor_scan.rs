//! One full-input, original-W MOR snapshot before any row is emitted.
//! This is a finite legacy overwrite implementation, not a general Hudi merger.
use super::{
    failure::NativeFailure,
    mor_identity::{self, BatchDeclaration},
    mor_plan::{Kind, Plan},
    original_row,
    ranges::{Control, HeldRange, Permit, ReadError, ReadState},
    read_allocation::ReadAllocation,
    scan::Values,
    value_alias,
};
use arrow_array::RecordBatch;
use datafusion::{
    error::{DataFusionError, Result},
    execution::TaskContext,
};
use prisena_hudi::{
    delete_v3,
    log_framing::{self, BlockType, Frame, HeaderKey, ranges::FrameView},
    merge_selection::{self, DeleteIdentity, LogChange, RowIdentity, Side},
};
use prisena_parquet_admission::physical::{
    ExactRangeSource, PhysicalError, PhysicalLimits, PhysicalOptions, RangeBatchLease, RangeLimits,
    RangePurpose, prepare_ranges_with_options,
};
use prisena_plugin_sdk::{
    blocking_source::{BlockingBatches, ScanCheckpoint},
    local_table::query_reads::QueryTableReads,
    query_funding::{FundingError, QueryWorkingOwner, WorkingLease},
};
use std::{
    alloc::Layout,
    cell::RefCell,
    fmt,
    sync::{Arc, Weak},
};

const MAX_LOGS: usize = 64;
const MAX_GROUPS: usize = 32;
const MAX_PHYSICAL: usize = 2 * MAX_GROUPS;
const MAX_FRAMES: usize = 128;
const MAX_BATCHES: usize = 128;
const MAX_ROWS: usize = merge_selection::MAX_ROWS;
const MAX_LOG_BYTES: usize = 16 * 1024 * 1024;
const MAX_SINGLE_LOG: usize = log_framing::MAX_INPUT_BYTES;
const MAX_TEXT: usize = merge_selection::MAX_TEXT_BYTES;
const IO_QUANTUM: usize = 64 * 1024;
const ALIAS_BYTES: usize = 8 * 1024 * 1024;
// A per-output constructor refusal, NOT a cumulative byte allowance or a
// separately partitioned live pool. Every actual S+B reserve uses original W.
const SINGLE_ROW_BYTES: usize = 8 * 1024 * 1024;
const GRAPH_WORK: usize = 64 * 1024 * 1024; // exact current bridge logical-work ceiling

type PhysicalLease = RangeBatchLease<HeldRange, Permit, Permit, QueryWorkingOwner>;

#[derive(Debug)]
enum Stop {
    Read(ReadError),
    Refused(&'static str),
}
impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(e) => fmt::Display::fmt(e, f),
            Self::Refused(s) => f.write_str(s),
        }
    }
}
#[derive(Debug)]
enum Cause {
    Read(ReadError),
    Refused(&'static str),
    Limit(&'static str),
    Allocation,
    Physical(PhysicalError<ReadError>),
    Framing(log_framing::Error<Stop>),
    Delete(delete_v3::Error<Stop>),
    Identity(mor_identity::Error<Stop>),
    Selection(merge_selection::TypedError<Stop>),
    Alias(value_alias::AliasError<ReadError>),
    OriginalRow(original_row::Error<ReadError, Permit>),
}
fn stop(s: Stop) -> Cause {
    match s {
        Stop::Read(e) => Cause::Read(e),
        Stop::Refused(s) => Cause::Refused(s),
    }
}
fn physical(e: PhysicalError<ReadError>) -> Cause {
    match e {
        PhysicalError::Interrupted(e) => Cause::Read(e),
        PhysicalError::Footer(prisena_parquet_admission::FooterError::Interrupted(e)) => {
            Cause::Read(e)
        }
        e => Cause::Physical(e),
    }
}
fn framing(e: log_framing::Error<Stop>) -> Cause {
    match e {
        log_framing::Error::Interrupted(e) | log_framing::Error::Visitor(e) => stop(e),
        e => Cause::Framing(e),
    }
}
fn deletion(e: delete_v3::Error<Stop>) -> Cause {
    match e {
        delete_v3::Error::Interrupted(e) | delete_v3::Error::Visitor(e) => stop(e),
        e => Cause::Delete(e),
    }
}
fn identity(e: mor_identity::Error<Stop>) -> Cause {
    match e {
        mor_identity::Error::Interrupted(e) | mor_identity::Error::Visitor(e) => stop(e),
        e => Cause::Identity(e),
    }
}
fn selection(e: merge_selection::TypedError<Stop>) -> Cause {
    match e {
        merge_selection::TypedError::Selection(
            merge_selection::Error::Interrupted(e) | merge_selection::Error::Visitor(e),
        ) => stop(e),
        e => Cause::Selection(e),
    }
}
fn alias(e: value_alias::AliasError<ReadError>) -> Cause {
    match e {
        value_alias::AliasError::Interrupted(e) => Cause::Read(e),
        value_alias::AliasError::Arrow(error) => {
            drop(error);
            Cause::Refused("MOR alias Arrow validation")
        }
        e => Cause::Alias(e),
    }
}
impl Cause {
    fn classification(&self) -> NativeFailure {
        match self {
            Self::Read(ReadError::Closed) => NativeFailure::Closed,
            Self::Limit(axis) if axis.contains("work") => NativeFailure::BudgetWork,
            Self::Read(ReadError::Funding(_)) | Self::Limit(_) => NativeFailure::BudgetStorage,
            Self::Read(_) => NativeFailure::Binding,
            Self::Allocation => NativeFailure::Allocation,
            Self::Physical(e) => super::failure::physical(e),
            Self::Alias(value_alias::AliasError::Allocation) => NativeFailure::Allocation,
            Self::Alias(value_alias::AliasError::Limit(_)) => NativeFailure::BudgetAlias,
            Self::Alias(value_alias::AliasError::Unsupported(_)) => NativeFailure::UnsupportedAlias,
            Self::Alias(_) => NativeFailure::MalformedAlias,
            Self::OriginalRow(error) => original_row_failure(error.kind(), error.classification()),
            Self::Framing(log_framing::Error::Limit {
                axis: log_framing::Axis::Work,
                ..
            })
            | Self::Delete(delete_v3::Error::Limit {
                axis: delete_v3::Axis::Work,
                ..
            }) => NativeFailure::BudgetWork,
            Self::Framing(log_framing::Error::Limit {
                axis: log_framing::Axis::ValueBytes | log_framing::Axis::ContentBytes,
                ..
            }) => NativeFailure::BudgetValues,
            Self::Framing(
                log_framing::Error::Limit { .. }
                | log_framing::Error::Quote(log_framing::QuoteError::InputBytes),
            ) => NativeFailure::BudgetStorage,
            Self::Delete(delete_v3::Error::Limit { .. }) => NativeFailure::BudgetValues,
            Self::Framing(
                log_framing::Error::Unsupported { .. }
                | log_framing::Error::Quote(log_framing::QuoteError::Policy),
            )
            | Self::Delete(delete_v3::Error::Unsupported { .. } | delete_v3::Error::Policy)
            | Self::Identity(
                mor_identity::Error::Profile(_)
                | mor_identity::Error::UnknownProperty
                | mor_identity::Error::Policy,
            )
            | Self::Selection(
                merge_selection::TypedError::NullDeleteOrdering { .. }
                | merge_selection::TypedError::Selection(
                    merge_selection::Error::DeletionUnsupported(_) | merge_selection::Error::Policy,
                ),
            ) => NativeFailure::UnsupportedPhysical,
            Self::Identity(mor_identity::Error::Limit(axis))
            | Self::Selection(merge_selection::TypedError::Selection(
                merge_selection::Error::Limit(axis),
            )) => {
                if axis.contains("work") {
                    NativeFailure::BudgetWork
                } else {
                    NativeFailure::BudgetValues
                }
            }
            Self::Identity(_) => NativeFailure::Schema,
            Self::Refused(_) | Self::Framing(_) | Self::Delete(_) | Self::Selection(_) => {
                NativeFailure::MalformedPhysical
            }
        }
    }
}
// Exact distinct Box Layout: never reuse the smaller COW error quote. A dynamic
// OriginalRow cause (and its S+B) dies before the Box-covering original W.
#[derive(Debug)]
struct MorPaidError {
    cause: Cause,
    _original: WorkingLease,
}
impl fmt::Display for MorPaidError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.cause {
            Cause::Read(e) => fmt::Display::fmt(e, f),
            Cause::Physical(e) => fmt::Display::fmt(e, f),
            Cause::Framing(e) => fmt::Display::fmt(e, f),
            Cause::Delete(e) => fmt::Display::fmt(e, f),
            Cause::Limit(s) => write!(f, "Hudi MOR limit exceeded: {s}"),
            Cause::Refused(s) => write!(f, "Hudi MOR snapshot refused: {s}"),
            Cause::Identity(e) => write!(f, "Hudi MOR identity refused: {e:?}"),
            Cause::Selection(e) => write!(f, "Hudi MOR selection refused: {e:?}"),
            Cause::Alias(e) => write!(f, "Hudi MOR alias refused: {e:?}"),
            Cause::OriginalRow(e) => {
                write!(f, "Hudi MOR original row refused: {}", e.classification())
            }
            _ => f.write_str("Hudi MOR snapshot admission failed"),
        }
    }
}
impl std::error::Error for MorPaidError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.cause {
            Cause::Read(ReadError::Source(e)) => Some(e),
            _ => None,
        }
    }
}
fn admission() -> DataFusionError {
    // Same framework failed-admission boundary as the SDK/COW path, before a
    // native error Box exists. This does not manufacture a successful permit.
    DataFusionError::ResourcesExhausted("Hudi MOR source admission refused".into())
}
fn add(a: usize, b: usize) -> std::result::Result<usize, FundingError> {
    a.checked_add(b).ok_or(FundingError::Arithmetic)
}
fn slots<T>(n: usize) -> std::result::Result<usize, FundingError> {
    Layout::array::<T>(n)
        .map(|l| l.size())
        .map_err(|_| FundingError::ControlStorage)
}
fn vector<T>(n: usize) -> std::result::Result<Vec<T>, Cause> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| Cause::Allocation)?;
    if v.capacity() != n {
        return Err(Cause::Allocation);
    }
    Ok(v)
}
fn push<T>(v: &mut Vec<T>, x: T) -> std::result::Result<(), Stop> {
    if v.len() == v.capacity() {
        return Err(Stop::Refused("MOR prepaid slots exhausted"));
    }
    v.push(x);
    Ok(())
}
struct WholeLog {
    bytes: Vec<u8>,
    _original: WorkingLease,
}
struct OwnedBatch {
    batch: RecordBatch,
    slice: usize,
    block: Option<usize>,
    side: Side,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Address {
    batch: usize,
    row: usize,
}
#[derive(Clone, Copy)]
struct Framed<'a> {
    log: usize,
    frame: Frame<'a>,
}
struct DataIdentity<'a> {
    identity: RowIdentity<'a>,
    address: Address,
    block: usize,
}
struct DeleteIdentityAt<'a> {
    identity: DeleteIdentity<'a>,
    block: usize,
}
struct Snapshot {
    batches: Vec<OwnedBatch>,
    selected: Vec<Address>,
    next: usize,
}

// One call-wide set of finite ledgers. Successful calls debit actual public
// component work; failures terminate this execution. No per-file counter reset.
struct Work {
    framing: usize,
    binding: usize,
    deletes: usize,
    graph: usize,
    physical: usize,
    physical_sources: usize,
    alias_bytes: usize,
}
impl Work {
    fn new() -> Self {
        Self {
            framing: log_framing::MAX_WORK_STEPS,
            binding: MAX_LOG_BYTES * 2,
            deletes: delete_v3::MAX_WORK,
            graph: GRAPH_WORK,
            physical: MAX_PHYSICAL * 2 * PhysicalLimits::hudi_v6_cow().max_work_steps,
            physical_sources: MAX_PHYSICAL,
            alias_bytes: ALIAS_BYTES,
        }
    }
    fn debit(slot: &mut usize, amount: usize) -> std::result::Result<(), Cause> {
        *slot = slot
            .checked_sub(amount)
            .ok_or(Cause::Limit("input-wide work/constructor allowance"))?;
        Ok(())
    }
    fn physical(&mut self) -> std::result::Result<(), Cause> {
        // Range preparation currently exposes only its fixed component policy,
        // not a narrowed caller Work. Prepay BOTH preparation+reader maxima
        // before entering them. This is logical admission, not measured CPU.
        Self::debit(&mut self.physical_sources, 1)?;
        Self::debit(
            &mut self.physical,
            2 * PhysicalLimits::hudi_v6_cow().max_work_steps,
        )
    }
}
fn compare(work: &RefCell<Work>, a: &[u8], b: &[u8]) -> std::result::Result<(), Stop> {
    let n = a
        .len()
        .min(b.len())
        .checked_add(1)
        .ok_or(Stop::Refused("MOR compare overflow"))?;
    Work::debit(&mut work.borrow_mut().binding, n)
        .map_err(|_| Stop::Refused("MOR binding work"))?;
    if a != b {
        return Err(Stop::Refused("whole log differs from planned metadata"));
    }
    Ok(())
}
fn bind_frame(
    raw: &[u8],
    frame: Frame<'_>,
    planned: FrameView<'_>,
    work: &RefCell<Work>,
) -> std::result::Result<(), Stop> {
    Work::debit(
        &mut work.borrow_mut().binding,
        planned.headers().len() * 12 + 32,
    )
    .map_err(|_| Stop::Refused("MOR frame binding work"))?;
    if frame.ordinal() != planned.ordinal()
        || frame.block_type() != planned.block_type()
        || frame.wire().range() != planned.wire_range()
        || frame.header_wire().range() != planned.header_range()
        || frame.content().range() != planned.content_range()
        || frame.footer_wire().range() != planned.footer_range()
        || frame.headers().len() != planned.headers().len()
    {
        return Err(Stop::Refused("whole frame ranges/profile disagree with P"));
    }
    let (range, bytes) = planned.captured_prefix();
    compare(
        work,
        raw.get(range)
            .ok_or(Stop::Refused("planned prefix extent"))?,
        bytes,
    )?;
    let (range, bytes) = planned.captured_trailer();
    compare(
        work,
        raw.get(range)
            .ok_or(Stop::Refused("planned trailer extent"))?,
        bytes,
    )?;
    for (a, b) in frame.headers().zip(planned.headers()) {
        if a.key() != b.key()
            || a.wire().range() != b.wire_range()
            || a.value().range() != b.value_range()
        {
            return Err(Stop::Refused("whole header origin differs from P"));
        }
        compare(work, a.value().bytes(), b.bytes())?;
    }
    if !matches!(
        frame.block_type(),
        BlockType::ParquetData | BlockType::Delete
    ) || frame
        .headers()
        .any(|h| !matches!(h.key(), HeaderKey::Schema | HeaderKey::InstantTime))
        || frame.header(HeaderKey::InstantTime).is_none()
        || (frame.block_type() == BlockType::ParquetData
            && frame.header(HeaderKey::Schema).is_none())
    {
        return Err(Stop::Refused("MOR full frame profile"));
    }
    if let Some(h) = frame.header(HeaderKey::Schema)
        && h.text().is_empty()
    {
        return Err(Stop::Refused("MOR empty table/writer schema"));
    }
    if frame.block_type() == BlockType::ParquetData && !envelope(frame.content().bytes()) {
        return Err(Stop::Refused("MOR embedded PAR1 envelope"));
    }
    Ok(())
}
fn envelope(b: &[u8]) -> bool {
    if b.len() < 12 || &b[..4] != b"PAR1" || &b[b.len() - 4..] != b"PAR1" {
        return false;
    }
    let n = u32::from_le_bytes([
        b[b.len() - 8],
        b[b.len() - 7],
        b[b.len() - 6],
        b[b.len() - 5],
    ]);
    n > 0 && usize::try_from(n).is_ok_and(|n| n <= b.len() - 12)
}

struct MorBatches {
    snapshot: Option<Snapshot>,
    output_control: Option<Control>,
    values: Values,
    scope: ReadAllocation<ReadState>,
    actual_task: Weak<TaskContext>,
    working: QueryWorkingOwner,
    checkpoint: ScanCheckpoint,
    batch_rows: usize,
    work: RefCell<Work>,
    ready: bool,
    failed: bool,
    error: Option<WorkingLease>,
    // Every native Vec/Box above and every transient staging Vec dies first.
    _native: WorkingLease,
}
impl MorBatches {
    fn check(&self) -> std::result::Result<(), Cause> {
        (self.checkpoint)().map_err(|e| Cause::Read(ReadError::Checkpoint(e)))
    }
    fn read_logs(&self, plan: &Plan) -> std::result::Result<Vec<WholeLog>, Cause> {
        if plan.logs().len() > MAX_LOGS
            || plan.slices().len() > MAX_GROUPS
            || plan.slices().is_empty()
        {
            return Err(Cause::Limit("MOR plan count"));
        }
        let mut total = 0usize;
        for log in plan.logs() {
            let n = usize::try_from(log.source.observed_length)
                .map_err(|_| Cause::Limit("log extent"))?;
            if n == 0 || n > MAX_SINGLE_LOG {
                return Err(Cause::Limit("single log bytes"));
            }
            total = total
                .checked_add(n)
                .filter(|n| *n <= MAX_LOG_BYTES)
                .ok_or(Cause::Limit("whole log bytes"))?;
        }
        let mut logs = vector::<WholeLog>(MAX_LOGS)?;
        for log in plan.logs() {
            self.check()?;
            let n = usize::try_from(log.source.observed_length)
                .map_err(|_| Cause::Limit("log extent"))?;
            Work::debit(
                &mut self.work.borrow_mut().binding,
                n.checked_mul(2)
                    .ok_or(Cause::Limit("whole log copy work"))?,
            )?;
            let original = self
                .working
                .reserve(n)
                .map_err(|e| Cause::Read(ReadError::Funding(e)))?;
            let mut bytes = vector::<u8>(n)?;
            bytes.resize(n, 0);
            let task = self
                .actual_task
                .upgrade()
                .ok_or(Cause::Read(ReadError::Closed))?;
            let (source, mut control) = HeldRange::execution(
                &self.scope,
                log.source.member,
                self.working.clone(),
                &task,
                self.checkpoint.clone(),
            )
            .map_err(Cause::Read)?;
            if source.length() != log.source.observed_length {
                return Err(Cause::Refused("whole log observed length"));
            }
            let mut at = 0usize;
            while at < n {
                self.check()?;
                let end = at.checked_add(IO_QUANTUM).unwrap_or(n).min(n);
                let scratch = QueryTableReads::read_storage_bytes(end - at)
                    .map_err(|e| Cause::Read(ReadError::Source(e)))?;
                let actual = source
                    .read_exact(
                        RangePurpose::ColumnChunk,
                        at as u64..end as u64,
                        u64::try_from(scratch).map_err(|_| Cause::Limit("SDK scratch"))?,
                        &mut control,
                    )
                    .map_err(Cause::Read)?;
                if actual.len() != end - at {
                    return Err(Cause::Refused("incomplete whole log read"));
                }
                bytes[at..end].copy_from_slice(&actual);
                at = end;
            }
            // Only a successful complete fill can become a Whole frame input.
            push(
                &mut logs,
                WholeLog {
                    bytes,
                    _original: original,
                },
            )
            .map_err(stop)?;
        }
        Ok(logs)
    }
    fn frames<'a>(
        &self,
        plan: &Plan,
        logs: &'a [WholeLog],
    ) -> std::result::Result<Vec<Framed<'a>>, Cause> {
        let mut all = vector::<Framed<'a>>(MAX_FRAMES)?;
        let mut headers = 0usize;
        let mut header_bytes = 0usize;
        for (li, log) in logs.iter().enumerate() {
            let planned = plan
                .logs()
                .get(li)
                .ok_or(Cause::Refused("whole log index"))?
                .metadata();
            let remaining = self.work.borrow().framing;
            let limits = log_framing::Limits {
                blocks: MAX_FRAMES - all.len(),
                total_header_entries: log_framing::MAX_TOTAL_HEADER_ENTRIES - headers,
                total_header_bytes: log_framing::MAX_TOTAL_HEADER_BYTES - header_bytes,
                work_steps: remaining,
                ..Default::default()
            };
            let seen = std::cell::Cell::new(0usize);
            let result = log_framing::visit(
                &log.bytes,
                &limits,
                || {
                    self.check().map_err(|e| match e {
                        Cause::Read(e) => Stop::Read(e),
                        _ => Stop::Refused("MOR checkpoint"),
                    })
                },
                |f| {
                    let expected = planned
                        .frame(f.ordinal())
                        .ok_or(Stop::Refused("unplanned whole frame"))?;
                    bind_frame(&log.bytes, f, expected, &self.work)?;
                    seen.set(seen.get() + 1);
                    push(&mut all, Framed { log: li, frame: f })
                },
            )
            .map_err(framing)?;
            if seen.get() != planned.frames() {
                return Err(Cause::Refused("omitted planned frame"));
            }
            let mut work = self.work.borrow_mut();
            Work::debit(&mut work.framing, result.work_steps)?;
            headers = headers
                .checked_add(result.header_entries)
                .filter(|n| *n <= log_framing::MAX_TOTAL_HEADER_ENTRIES)
                .ok_or(Cause::Limit("whole headers"))?;
            header_bytes = header_bytes
                .checked_add(result.header_bytes)
                .filter(|n| *n <= log_framing::MAX_TOTAL_HEADER_BYTES)
                .ok_or(Cause::Limit("whole header bytes"))?;
        }
        Ok(all)
    }
    fn decode(
        &self,
        block: Option<usize>,
        slice: usize,
        batches: &mut Vec<OwnedBatch>,
        rows: &mut usize,
    ) -> std::result::Result<(), Cause> {
        self.check()?;
        self.work.borrow_mut().physical()?;
        let plan = self.scope.get().mor_plan().map_err(Cause::Read)?;
        let source = plan
            .slices()
            .get(slice)
            .ok_or(Cause::Refused("physical slice"))?
            .base;
        let task = self
            .actual_task
            .upgrade()
            .ok_or(Cause::Read(ReadError::Closed))?;
        let pair = |which: Option<usize>| match which {
            Some(b) => HeldRange::execution_embedded(
                &self.scope,
                b,
                self.working.clone(),
                &task,
                self.checkpoint.clone(),
            ),
            None => HeldRange::execution(
                &self.scope,
                source.member,
                self.working.clone(),
                &task,
                self.checkpoint.clone(),
            ),
        };
        let (source, mut control) = pair(block).map_err(Cause::Read)?;
        let prepared = prepare_ranges_with_options(
            source,
            self.working.clone(),
            RangeLimits::bounded_columns(),
            PhysicalOptions::hudi_v6_cow(),
            &mut control,
        )
        .map_err(physical)?;
        let count = prepared.schema().num_columns();
        if count == 0 || count > PhysicalLimits::hudi_v6_cow().max_leaves {
            return Err(Cause::Refused("all physical columns"));
        }
        // The fixed leaf Vec has its own exact prior native slot reservation.
        let mut leaves = vector::<usize>(PhysicalLimits::hudi_v6_cow().max_leaves)?;
        leaves.extend(0..count);
        let mut reader = prepared
            .reader(&leaves, self.batch_rows, control)
            .map_err(physical)?;
        let (_, mut control) = pair(block).map_err(Cause::Read)?;
        for next in reader.by_ref() {
            self.check()?;
            let (batch, _, lease) = next.map_err(physical)?.into_parts();
            if batches.len() == MAX_BATCHES {
                return Err(Cause::Limit("all input batches"));
            }
            *rows = rows
                .checked_add(batch.num_rows())
                .filter(|n| *n <= MAX_ROWS)
                .ok_or(Cause::Limit("all input records"))?;
            let mut limits = value_alias::Limits {
                work: self.work.borrow().graph,
                ..value_alias::Limits::default()
            };
            let q = value_alias::quote::<PhysicalLease, _>(&batch, limits, &mut control)
                .map_err(alias)?;
            Work::debit(&mut self.work.borrow_mut().graph, q.charged_work)?;
            if batch.schema_ref().as_ref() != self.values.schema().as_ref() {
                return Err(Cause::Refused("MOR full physical schema differs"));
            }
            let batch = batch
                .with_schema(self.values.schema().clone())
                .map_err(|_| Cause::Refused("MOR original P schema"))?;
            limits.work = self.work.borrow().graph;
            let q = value_alias::quote::<PhysicalLease, _>(&batch, limits, &mut control)
                .map_err(alias)?;
            {
                let mut work = self.work.borrow_mut();
                Work::debit(
                    &mut work.graph,
                    q.charged_work
                        .checked_mul(2)
                        .ok_or(Cause::Limit("graph work"))?,
                )?;
                Work::debit(&mut work.alias_bytes, q.requested_bytes)
                    .map_err(|_| Cause::Limit("input alias constructor storage"))?;
            }
            // attach repeats exactly the admitted immutable graph quote.
            limits.work = q.charged_work;
            limits.requested_bytes = q.requested_bytes;
            let batch =
                value_alias::attach(value_alias::Input::new(batch, lease), limits, &mut control)
                    .map_err(alias)?;
            push(
                batches,
                OwnedBatch {
                    batch,
                    slice,
                    block,
                    side: if block.is_some() {
                        Side::Log
                    } else {
                        Side::Base
                    },
                },
            )
            .map_err(stop)?;
        }
        if !reader.is_complete() {
            return Err(Cause::Refused("MOR incomplete physical reader"));
        }
        Ok(())
    }
    fn build(&self) -> std::result::Result<Snapshot, Cause> {
        self.check()?;
        let plan = self.scope.get().mor_plan().map_err(Cause::Read)?;
        let logs = self.read_logs(plan)?;
        let frames = self.frames(plan, &logs)?;
        if plan.blocks().len() > MAX_GROUPS {
            return Err(Cause::Limit("eligible blocks"));
        }
        let mut seen = [false; MAX_GROUPS];
        // Rebind every installed eligible address to a genuine Whole frame.
        for framed in &frames {
            Work::debit(&mut self.work.borrow_mut().binding, plan.blocks().len() + 1)?;
            for (bi, b) in plan.blocks().iter().enumerate() {
                if b.log == framed.log && b.frame == framed.frame.ordinal() {
                    if seen[bi]
                        || b.slice >= plan.slices().len()
                        || !plan.slices()[b.slice].logs.contains(&framed.log)
                        || plan.slices()[b.slice].block != Some(bi)
                        || b.content
                            != (framed.frame.content().range().start as u64
                                ..framed.frame.content().range().end as u64)
                        || !matches!(
                            (b.kind, framed.frame.block_type()),
                            (Kind::Parquet, BlockType::ParquetData)
                                | (Kind::DedicatedDelete, BlockType::Delete)
                        )
                        || framed
                            .frame
                            .header(HeaderKey::Schema)
                            .map(|h| h.value().range())
                            != b.schema_header
                        || framed
                            .frame
                            .header(HeaderKey::InstantTime)
                            .map(|h| h.value().range())
                            != Some(b.instant_header.clone())
                    {
                        return Err(Cause::Refused("eligible frame origin/profile differs"));
                    }
                    let (operation, operation_member) = plan
                        .operation(bi)
                        .ok_or(Cause::Refused("missing actual completed operation"))?;
                    if !operation.permits_kind(b.kind) {
                        return Err(Cause::Refused("completed operation/block kind"));
                    }
                    let instant = framed
                        .frame
                        .header(HeaderKey::InstantTime)
                        .ok_or(Cause::Refused("operation instant header"))?
                        .text();
                    let entries = &self.scope.get().session.timeline.entries;
                    Work::debit(
                        &mut self.work.borrow_mut().binding,
                        entries
                            .len()
                            .checked_mul(instant.len() + 14)
                            .ok_or(Cause::Limit("operation source work"))?,
                    )?;
                    if !entries.iter().any(|entry| {
                        entry.completed
                            && entry.canonical
                            && entry.payload == Some(operation_member)
                            && entry.name.strip_suffix(".deltacommit") == Some(instant)
                    }) || self
                        .scope
                        .get()
                        .session
                        .source
                        .metadata_bytes(operation_member)
                        .is_err()
                    {
                        return Err(Cause::Refused("completed operation member correspondence"));
                    }
                    seen[bi] = true;
                }
            }
        }
        if seen[..plan.blocks().len()].iter().any(|s| !*s) {
            return Err(Cause::Refused("missing eligible whole frame"));
        }
        let mut batches = vector::<OwnedBatch>(MAX_BATCHES)?;
        let mut rows = 0usize;
        for slice in 0..plan.slices().len() {
            self.decode(None, slice, &mut batches, &mut rows)?;
        }
        for (bi, b) in plan.blocks().iter().enumerate() {
            if b.kind == Kind::Parquet {
                self.decode(Some(bi), b.slice, &mut batches, &mut rows)?;
            }
        }
        let mut deletes = vector::<DeleteIdentityAt<'_>>(MAX_ROWS)?;
        let mut text = 0usize;
        let mut array_blocks = 0usize;
        for framed in &frames {
            if framed.frame.block_type() != BlockType::Delete {
                continue;
            }
            self.check()?;
            Work::debit(
                &mut self.work.borrow_mut().binding,
                plan.slices().len() + plan.blocks().len() + 1,
            )?;
            let slice = plan
                .slices()
                .iter()
                .position(|s| s.logs.contains(&framed.log))
                .ok_or(Cause::Refused("delete slice"))?;
            let partition = plan
                .partition(&self.scope.get().session, slice)
                .ok_or(Cause::Refused("delete partition"))?;
            let group = u32::try_from(slice).map_err(|_| Cause::Limit("file group ordinal"))?;
            let eligible = plan
                .blocks()
                .iter()
                .position(|b| b.log == framed.log && b.frame == framed.frame.ordinal());
            let limits = delete_v3::Limits {
                records: MAX_ROWS - rows,
                text_bytes: MAX_TEXT - text,
                array_blocks: delete_v3::MAX_ARRAY_BLOCKS - array_blocks,
                work: self.work.borrow().deletes,
                ..Default::default()
            };
            let measured = delete_v3::visit(
                framed.frame,
                limits,
                || {
                    self.check().map_err(|e| match e {
                        Cause::Read(e) => Stop::Read(e),
                        _ => Stop::Refused("delete checkpoint"),
                    })
                },
                |d| {
                    let key = d
                        .key()
                        .value()
                        .ok_or(Stop::Refused("null delete key"))?
                        .value();
                    let path = d
                        .partition()
                        .value()
                        .ok_or(Stop::Refused("null delete partition"))?
                        .value();
                    compare(&self.work, path.as_bytes(), partition.as_bytes())?;
                    if key.is_empty() || matches!(d.ordering(), delete_v3::Ordering::Null) {
                        return Err(Stop::Refused("empty key/null typed delete ordering"));
                    }
                    if let Some(block) = eligible {
                        push(
                            &mut deletes,
                            DeleteIdentityAt {
                                identity: DeleteIdentity {
                                    key,
                                    partition: path,
                                    file_group: group,
                                    ordering: d.ordering(),
                                },
                                block,
                            },
                        )?;
                    }
                    Ok(())
                },
            )
            .map_err(deletion)?;
            rows = rows
                .checked_add(measured.records)
                .filter(|n| *n <= MAX_ROWS)
                .ok_or(Cause::Limit("all data/delete records"))?;
            text = text
                .checked_add(measured.text_bytes)
                .filter(|n| *n <= MAX_TEXT)
                .ok_or(Cause::Limit("all identity text"))?;
            array_blocks = array_blocks
                .checked_add(measured.array_blocks)
                .filter(|n| *n <= delete_v3::MAX_ARRAY_BLOCKS)
                .ok_or(Cause::Limit("delete array blocks"))?;
            Work::debit(&mut self.work.borrow_mut().deletes, measured.charged_work)?;
        }
        // These borrowed tables cannot outlive this build stack. Every backing
        // batch/log was filled before borrowing and remains owned until refs die.
        let mut base_inputs = vector::<BatchDeclaration<'_>>(MAX_BATCHES)?;
        let mut log_inputs = vector::<BatchDeclaration<'_>>(MAX_BATCHES)?;
        let mut base_slots = vector::<usize>(MAX_BATCHES)?;
        let mut log_slots = vector::<usize>(MAX_BATCHES)?;
        for (index, b) in batches.iter().enumerate() {
            self.check()?;
            let partition = plan
                .partition(&self.scope.get().session, b.slice)
                .ok_or(Cause::Refused("data partition"))?;
            let input = BatchDeclaration {
                batch: &b.batch,
                partition,
                file_group: u32::try_from(b.slice).map_err(|_| Cause::Limit("data file group"))?,
            };
            match b.side {
                Side::Base => {
                    push(&mut base_inputs, input).map_err(stop)?;
                    push(&mut base_slots, index).map_err(stop)?;
                }
                Side::Log => {
                    push(&mut log_inputs, input).map_err(stop)?;
                    push(&mut log_slots, index).map_err(stop)?;
                }
            }
        }
        let mut base = vector::<RowIdentity<'_>>(MAX_ROWS)?;
        let mut base_at = vector::<Address>(MAX_ROWS)?;
        let mut data = vector::<DataIdentity<'_>>(MAX_ROWS)?;
        let identity_limits = mor_identity::Limits {
            text_bytes: MAX_TEXT - text,
            ..Default::default()
        };
        mor_identity::visit_identities_for(
            plan.profile,
            &base_inputs,
            &log_inputs,
            identity_limits,
            || {
                self.check().map_err(|e| match e {
                    Cause::Read(e) => Stop::Read(e),
                    _ => Stop::Refused("identity checkpoint"),
                })
            },
            |at, value| {
                let slot = match at.side {
                    Side::Base => base_slots.get(at.batch),
                    Side::Log => log_slots.get(at.batch),
                }
                .copied()
                .ok_or(Stop::Refused("identity batch address"))?;
                let address = Address {
                    batch: slot,
                    row: at.row,
                };
                match at.side {
                    Side::Base => {
                        push(&mut base, value)?;
                        push(&mut base_at, address)?;
                    }
                    Side::Log => {
                        let block = batches[slot]
                            .block
                            .ok_or(Stop::Refused("data block address"))?;
                        push(
                            &mut data,
                            DataIdentity {
                                identity: value,
                                address,
                                block,
                            },
                        )?;
                    }
                }
                Ok(())
            },
        )
        .map_err(identity)?;
        let mut changes = vector::<LogChange<'_>>(MAX_ROWS)?;
        let mut log_at = vector::<Option<Address>>(MAX_ROWS)?;
        // Preserve installed block order and within-block original record order,
        // including delete gaps; never sort/filter before key selection.
        for (bi, _) in plan.blocks().iter().enumerate() {
            self.check()?;
            Work::debit(
                &mut self.work.borrow_mut().binding,
                data.len() + deletes.len() + 1,
            )?;
            for (index, d) in data.iter().enumerate() {
                if index % 256 == 0 {
                    self.check()?;
                }
                if d.block == bi {
                    push(&mut changes, LogChange::Data(d.identity)).map_err(stop)?;
                    push(&mut log_at, Some(d.address)).map_err(stop)?;
                }
            }
            for (index, d) in deletes.iter().enumerate() {
                if index % 256 == 0 {
                    self.check()?;
                }
                if d.block == bi {
                    push(&mut changes, LogChange::DedicatedDelete(d.identity)).map_err(stop)?;
                    push(&mut log_at, None).map_err(stop)?;
                }
            }
        }
        let selected = select_addresses(&base, &changes, &base_at, &log_at, || {
            self.check().map_err(|e| match e {
                Cause::Read(e) => Stop::Read(e),
                _ => Stop::Refused("selection checkpoint"),
            })
        })?;
        // All identity/delete refs and whole-log buffers die here, before the
        // owning Snapshot is returned. Native arena payment remains in caller.
        drop(changes);
        drop(base);
        drop(data);
        drop(deletes);
        drop(base_inputs);
        drop(log_inputs);
        drop(frames);
        drop(logs);
        Ok(Snapshot {
            batches,
            selected,
            next: 0,
        })
    }
    fn next_checked(&mut self) -> std::result::Result<Option<RecordBatch>, Cause> {
        self.check()?;
        if !self.ready {
            self.snapshot = Some(self.build()?);
            self.ready = true;
        }
        let snapshot = self
            .snapshot
            .as_mut()
            .ok_or(Cause::Refused("missing admitted snapshot"))?;
        let Some(address) = snapshot.selected.get(snapshot.next).copied() else {
            self.snapshot = None;
            self.output_control = None;
            return Ok(None);
        };
        let batch = &snapshot
            .batches
            .get(address.batch)
            .ok_or(Cause::Refused("selected batch address"))?
            .batch;
        let control = self
            .output_control
            .as_mut()
            .ok_or(Cause::Refused("missing output W control"))?;
        let mut limits = value_alias::Limits {
            work: self.work.borrow().graph,
            ..value_alias::Limits::default()
        };
        let q = original_row::quote(batch, address.row, limits, control).map_err(row_error)?;
        // External quote + slice's repeated quote + sliced bridge graph. The
        // full checked graph bounds its slice. Count additional constructor
        // traversals conservatively BEFORE entering infallible Arrow slicing.
        let required = q
            .full_graph
            .charged_work
            .checked_mul(3)
            .and_then(|n| n.checked_add(q.sliced_nodes.checked_mul(2)?))
            .and_then(|n| n.checked_add(q.slice_vectors.checked_mul(2)?))
            .ok_or(Cause::Limit("output work sum"))?;
        Work::debit(&mut self.work.borrow_mut().graph, required)?;
        if q.total_requested_bytes_upper > SINGLE_ROW_BYTES {
            return Err(Cause::Limit("single output constructor Layout"));
        }
        limits.work = q.full_graph.charged_work;
        let result = original_row::slice(batch, address.row, limits, control).map_err(row_error)?;
        snapshot.next += 1;
        Ok(Some(result))
    }
    fn failure(&mut self, cause: Cause) -> DataFusionError {
        self.failed = true;
        self.snapshot = None;
        self.output_control = None;
        if let Cause::Read(ReadError::Checkpoint(original)) = cause {
            return original;
        }
        if let Cause::Read(e) = &cause
            && super::ranges::is_closed(e)
            && let Err(original) = (self.checkpoint)()
        {
            return original;
        }
        self.scope.get().record_native(cause.classification());
        let Some(original) = self.error.take() else {
            return admission();
        };
        DataFusionError::External(Box::new(MorPaidError {
            cause,
            _original: original,
        }))
    }
}
fn select_addresses(
    base: &[RowIdentity<'_>],
    changes: &[LogChange<'_>],
    base_at: &[Address],
    log_at: &[Option<Address>],
    checkpoint: impl FnMut() -> std::result::Result<(), Stop>,
) -> std::result::Result<Vec<Address>, Cause> {
    if base.len() != base_at.len() || changes.len() != log_at.len() {
        return Err(Cause::Refused("identity address cardinality"));
    }
    let mut selected = vector::<Address>(MAX_ROWS)?;
    merge_selection::visit_changes(
        base,
        changes,
        merge_selection::Limits::default(),
        checkpoint,
        |at| {
            let address = match at.side {
                Side::Base => base_at.get(at.ordinal).copied(),
                Side::Log => log_at.get(at.ordinal).copied().flatten(),
            }
            .ok_or(Stop::Refused("selector emitted a delete/foreign address"))?;
            push(&mut selected, address)
        },
    )
    .map_err(selection)?;
    Ok(selected)
}

fn original_row_failure(kind: original_row::Kind, axis: &str) -> NativeFailure {
    match kind {
        original_row::Kind::Limit if axis.contains("work") => NativeFailure::BudgetWork,
        original_row::Kind::Limit => NativeFailure::BudgetAlias,
        original_row::Kind::Unsupported => NativeFailure::UnsupportedAlias,
        original_row::Kind::Allocation => NativeFailure::Allocation,
        original_row::Kind::Malformed | original_row::Kind::Interrupted => {
            NativeFailure::MalformedAlias
        }
    }
}

fn row_error(e: original_row::Error<ReadError, Permit>) -> Cause {
    if e.kind() == original_row::Kind::Interrupted {
        match e.into_interrupted() {
            Some(e) => Cause::Read(e),
            None => Cause::Refused("original row interrupted invariant"),
        }
    } else {
        Cause::OriginalRow(e)
    }
}
impl Iterator for MorBatches {
    type Item = Result<RecordBatch>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.failed || (self.ready && self.snapshot.is_none()) {
            return None;
        }
        match self.next_checked() {
            Ok(Some(b)) => Some(Ok(b)),
            Ok(None) => None,
            Err(e) => Some(Err(self.failure(e))),
        }
    }
}

/// Actual native constructor controls, including all staging arrays at their
/// exact private Layouts. No borrowed array outlives build; the same original W
/// covers every temporary overlap plus the moved owning Snapshot arrays.
fn native_quote() -> std::result::Result<usize, FundingError> {
    let mut n = add(
        Layout::new::<MorBatches>().size(),
        Layout::new::<MorPaidError>().size(),
    )?;
    for bytes in [
        slots::<WholeLog>(MAX_LOGS)?,
        slots::<OwnedBatch>(MAX_BATCHES)?,
        slots::<Framed<'static>>(MAX_FRAMES)?,
        slots::<DeleteIdentityAt<'static>>(MAX_ROWS)?,
        slots::<BatchDeclaration<'static>>(MAX_BATCHES)?
            .checked_mul(2)
            .ok_or(FundingError::Arithmetic)?,
        slots::<usize>(MAX_BATCHES)?
            .checked_mul(2)
            .ok_or(FundingError::Arithmetic)?,
        slots::<usize>(PhysicalLimits::hudi_v6_cow().max_leaves)?,
        slots::<RowIdentity<'static>>(MAX_ROWS)?,
        slots::<Address>(MAX_ROWS)?
            .checked_mul(2)
            .ok_or(FundingError::Arithmetic)?,
        slots::<DataIdentity<'static>>(MAX_ROWS)?,
        slots::<LogChange<'static>>(MAX_ROWS)?,
        slots::<Option<Address>>(MAX_ROWS)?,
    ] {
        n = add(n, bytes)?;
    }
    Ok(n)
}
pub(crate) fn working_control_quote() -> std::result::Result<usize, FundingError> {
    add(
        native_quote()?,
        prisena_plugin_sdk::blocking_source::funded_source_execution_control_bytes()?,
    )
}
#[derive(Clone, Copy, Debug)]
pub(super) struct WorkingBudget {
    pub bytes: usize,
    /// One execution's conservative cumulative ceilings. Root composes P/final
    /// verification/ordinary multiple scans into the one SDK query-wide limits.
    pub metadata_reads: u64,
    pub data_reads: u64,
    pub total_reads: u64,
}
pub(super) fn working_budget() -> std::result::Result<WorkingBudget, FundingError> {
    let p = PhysicalLimits::hudi_v6_cow();
    let mut bytes = working_control_quote()?;
    for n in [
        MAX_LOG_BYTES,
        usize::try_from(p.max_working_bytes).map_err(|_| FundingError::Arithmetic)?,
        ALIAS_BYTES,
        SINGLE_ROW_BYTES,
        QueryTableReads::read_storage_bytes(IO_QUANTUM)
            .map_err(|_| FundingError::ControlStorage)?,
        // Conservative public upper for an already cached original source
        // failure while another callback/final fence still has live state.
        // It includes an unused zero-buffer owner, not a private Layout claim.
        QueryTableReads::read_storage_bytes(0).map_err(|_| FundingError::ControlStorage)?,
    ] {
        bytes = add(bytes, n)?;
    }
    let sources = u64::try_from(MAX_PHYSICAL).map_err(|_| FundingError::Arithmetic)?;
    let metadata_reads = sources
        .checked_mul(
            (p.footer.max_input_bytes as u64)
                .checked_add(12)
                .ok_or(FundingError::Arithmetic)?,
        )
        .ok_or(FundingError::Arithmetic)?;
    // The range component total includes metadata; conservative Data charging
    // this full bound does not invent measured counters or successful delivery.
    let data_reads = sources
        .checked_mul(RangeLimits::bounded_columns().max_requested_bytes)
        .and_then(|n| n.checked_add(MAX_LOG_BYTES as u64))
        .ok_or(FundingError::Arithmetic)?;
    Ok(WorkingBudget {
        bytes,
        metadata_reads,
        data_reads,
        total_reads: metadata_reads
            .checked_add(data_reads)
            .ok_or(FundingError::Arithmetic)?,
    })
}

fn starting_read(error: ReadError, checkpoint: &ScanCheckpoint) -> DataFusionError {
    if let ReadError::Checkpoint(original) = error {
        return original;
    }
    if super::ranges::is_closed(&error)
        && let Err(original) = checkpoint()
    {
        return original;
    }
    admission()
}

pub(super) fn start(
    scope: ReadAllocation<ReadState>,
    values: Values,
    batch_rows: usize,
    checkpoint: ScanCheckpoint,
    working: QueryWorkingOwner,
    actual_task: &Arc<TaskContext>,
) -> Result<BlockingBatches> {
    checkpoint()?;
    scope
        .get()
        .validate_task(actual_task)
        .map_err(|e| starting_read(e, &checkpoint))?;
    working
        .validate_resource_context(actual_task)
        .map_err(|_| admission())?;
    drop(
        scope
            .get()
            .reads
            .execution(working.clone())
            .map_err(|_| admission())?,
    );
    if batch_rows == 0 {
        return Err(admission());
    }
    let native_bytes = native_quote()
        .map_err(|_| admission())?
        .checked_sub(Layout::new::<MorPaidError>().size())
        .ok_or_else(admission)?;
    let error = working
        .reserve(Layout::new::<MorPaidError>().size())
        .map_err(|_| admission())?;
    let native = working.reserve(native_bytes).map_err(|_| admission())?;
    let first = scope
        .get()
        .mor_plan()
        .map_err(|_| admission())?
        .slices()
        .first()
        .ok_or_else(admission)?
        .base
        .member;
    let (_, output_control) = HeldRange::execution(
        &scope,
        first,
        working.clone(),
        actual_task,
        checkpoint.clone(),
    )
    .map_err(|e| starting_read(e, &checkpoint))?;
    Ok(Box::new(MorBatches {
        snapshot: None,
        output_control: Some(output_control),
        values,
        scope,
        actual_task: Arc::downgrade(actual_task),
        working,
        checkpoint,
        batch_rows: batch_rows.min(PhysicalLimits::hudi_v6_cow().max_batch_rows),
        work: RefCell::new(Work::new()),
        ready: false,
        failed: false,
        error: Some(error),
        _native: native,
    }))
}

#[cfg(test)]
#[path = "mor_scan_tests.rs"]
mod tests;
