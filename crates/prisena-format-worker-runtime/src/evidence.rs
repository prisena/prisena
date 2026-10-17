//! Staged Run Evidence (ADR-0181): the Worker-wide ledger that bounds every
//! evidence segment waiting to be fetched, the writer that freezes one Run's
//! segment under its per-Run budget, and the sealed segment the runtime
//! serves by chunk.
//!
//! A segment is NDJSON, one record per line: its `head`, the plan phases,
//! the metric section (operator instances, observations, summaries) and its
//! `end`, in that order whatever order they were written in. Every byte but
//! the plan phases' counts against the per-Run budget (ADR-0181 decision 4):
//! the head, each metric line and the end record, line feeds included. The
//! plan phases are never counted; they are capped at
//! [`MAX_EVIDENCE_PLAN_SECTION_BYTES`] instead. Only metric pages are
//! admitted against the Worker's staged evidence limit: the head, the plan
//! phases and the end are always admitted, so a Run whose metrics the limit
//! refuses still keeps them. A refused line appends nothing, so a caller that
//! discards the metric section keeps no truncated subset. Sealing cuts the
//! bytes into chunks of exactly [`EVIDENCE_CHUNK_BYTES`] (the last one
//! shorter).
//!
//! Nothing is reserved at a Job's admission: a staged evidence limit never
//! turns a submission away, and lowering it never evicts a staged segment.
//! The ledger counts the bytes the pages actually retain (each page's
//! capacity), and dropping a writer or a sealed segment releases them.
//!
//! No production adapter writes a segment yet: the Query adapter adopts this
//! writer in a later change, together with the Job settings
//! `runMetricsMib` and `stagedEvidenceMib` that replace the defaults below.

use std::fmt;
use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use prisena_format_plugin_contract::grpc::{
    EVIDENCE_CHUNK_BYTES, MAX_EVIDENCE_PLAN_SECTION_BYTES, MAX_RUN_METRICS_BUDGET_BYTES,
};
use prisena_format_plugin_contract::{MIB, QueryRunEnvelopeV1};
use sha2::{Digest, Sha256};

use crate::job::AdapterFailure;

/// The default per-Run metrics budget: the Worker Job setting
/// `runMetricsMib`'s default (ADR-0181 decision 4). Each Query Job freezes
/// its own value with its policy.
pub const DEFAULT_RUN_METRICS_BUDGET_BYTES: u64 =
    prisena_format_plugin_contract::DEFAULT_RUN_METRICS_MIB * MIB;
/// The default Worker-wide limit on staged evidence: the Worker Job setting
/// `stagedEvidenceMib`'s default (ADR-0181 decision 4).
pub const DEFAULT_STAGED_EVIDENCE_LIMIT_BYTES: u64 =
    prisena_format_plugin_contract::DEFAULT_STAGED_EVIDENCE_MIB * MIB;

const _: () = {
    assert!(DEFAULT_RUN_METRICS_BUDGET_BYTES <= MAX_RUN_METRICS_BUDGET_BYTES);
    assert!(DEFAULT_RUN_METRICS_BUDGET_BYTES <= DEFAULT_STAGED_EVIDENCE_LIMIT_BYTES);
};

/// One page of a section, and one chunk of a sealed segment.
const PAGE_BYTES: usize = EVIDENCE_CHUNK_BYTES as usize;

/// Every staged evidence byte of one Worker: the pages of segments being
/// written and of sealed segments not yet released. Only a metric page is
/// checked against the limit; plan pages and sealing are always admitted,
/// so what is staged may stand above a lowered limit.
#[derive(Debug)]
pub(crate) struct StagedEvidenceLedger {
    limit: AtomicU64,
    staged: AtomicU64,
}

impl StagedEvidenceLedger {
    pub(crate) fn new(limit_bytes: u64) -> Arc<Self> {
        Arc::new(Self {
            limit: AtomicU64::new(limit_bytes),
            staged: AtomicU64::new(0),
        })
    }

    pub(crate) fn limit(&self) -> u64 {
        self.limit.load(Ordering::Acquire)
    }

    pub(crate) fn staged(&self) -> u64 {
        self.staged.load(Ordering::Acquire)
    }

    /// A new limit applies to later metric pages; nothing staged is evicted.
    pub(crate) fn set_limit(&self, limit_bytes: u64) {
        self.limit.store(limit_bytes, Ordering::Release);
    }

    fn try_reserve(&self, bytes: u64) -> bool {
        let limit = self.limit();
        self.staged
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |staged| {
                staged.checked_add(bytes).filter(|next| *next <= limit)
            })
            .is_ok()
    }

    fn reserve_unchecked(&self, bytes: u64) {
        let _ = self
            .staged
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |staged| {
                Some(staged.saturating_add(bytes))
            });
    }

    fn release(&self, bytes: u64) {
        let _ = self
            .staged
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |staged| {
                Some(staged.saturating_sub(bytes))
            });
    }
}

/// The ledger bytes one writer or sealed segment holds; dropping it releases
/// them, so a segment frozen by an adapter that then fails or panics leaks
/// nothing.
#[derive(Debug)]
struct LedgerHold {
    ledger: Arc<StagedEvidenceLedger>,
    bytes: u64,
}

impl LedgerHold {
    fn new(ledger: Arc<StagedEvidenceLedger>) -> Self {
        Self { ledger, bytes: 0 }
    }

    fn try_reserve(&mut self, bytes: u64) -> bool {
        let reserved = self.ledger.try_reserve(bytes);
        if reserved {
            self.bytes = self.bytes.saturating_add(bytes);
        }
        reserved
    }

    fn reserve_unchecked(&mut self, bytes: u64) {
        self.ledger.reserve_unchecked(bytes);
        self.bytes = self.bytes.saturating_add(bytes);
    }

    fn release(&mut self, bytes: u64) {
        let bytes = bytes.min(self.bytes);
        self.ledger.release(bytes);
        self.bytes -= bytes;
    }
}

impl Drop for LedgerHold {
    fn drop(&mut self) {
        self.ledger.release(self.bytes);
    }
}

/// Why a line or a seal was refused. A refused line appended nothing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvidenceWriteError {
    /// The head, the metric section and the end record would pass the Run's
    /// frozen budget.
    RunBudget { budget_bytes: u64 },
    /// The Worker's staged evidence limit refused the line's pages.
    StagingFull { limit_bytes: u64 },
    /// The plan phases would pass [`MAX_EVIDENCE_PLAN_SECTION_BYTES`].
    PlanTooLarge,
    /// The segment already has its head.
    HeadAlreadyWritten,
    /// A segment cannot be sealed without its head.
    HeadMissing,
    /// A page could not be allocated.
    Allocation,
}

impl fmt::Display for EvidenceWriteError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RunBudget { budget_bytes } => {
                write!(
                    formatter,
                    "the Run's {budget_bytes}-byte metrics budget is spent"
                )
            }
            Self::StagingFull { limit_bytes } => {
                write!(
                    formatter,
                    "the Worker's {limit_bytes}-byte staged evidence is full"
                )
            }
            Self::PlanTooLarge => formatter.write_str("the plan phases are too large"),
            Self::HeadAlreadyWritten => formatter.write_str("the segment already has its head"),
            Self::HeadMissing => formatter.write_str("the segment has no head"),
            Self::Allocation => formatter.write_str("an evidence page could not be allocated"),
        }
    }
}

impl std::error::Error for EvidenceWriteError {}

/// One section's lines, in pages of exactly [`PAGE_BYTES`] capacity. Only
/// the last page has room left.
#[derive(Default)]
struct Section {
    pages: Vec<Vec<u8>>,
    bytes: u64,
}

impl Section {
    fn free(&self) -> usize {
        self.pages
            .last()
            .map_or(0, |page| page.capacity() - page.len())
    }

    /// The new pages appending `bytes` more needs.
    fn pages_needed(&self, bytes: usize) -> usize {
        bytes.saturating_sub(self.free()).div_ceil(PAGE_BYTES)
    }

    fn capacity(&self) -> u64 {
        self.pages.iter().map(|page| page.capacity() as u64).sum()
    }

    /// Append `line` and its line feed into the last page's free room and
    /// then `pages`, which together hold enough room.
    fn append(&mut self, line: &[u8], pages: Vec<Vec<u8>>) {
        let start = self.pages.len().saturating_sub(1);
        self.pages.extend(pages);
        let mut pages = self.pages[start..].iter_mut();
        let mut page = pages.next();
        for mut part in [line, b"\n".as_slice()] {
            while !part.is_empty() {
                let Some(current) = page.as_mut() else {
                    unreachable!("an evidence line was appended without its room");
                };
                let room = current.capacity() - current.len();
                if room == 0 {
                    page = pages.next();
                    continue;
                }
                let take = room.min(part.len());
                current.extend_from_slice(&part[..take]);
                part = &part[take..];
            }
        }
        self.bytes += line.len() as u64 + 1;
    }
}

/// The sealed chunks being cut from a writer's sections: each is allocated
/// at exactly its final length, so the ledger counts what it retains.
struct ChunkCutter<'a> {
    hold: &'a mut LedgerHold,
    chunks: Vec<Arc<Vec<u8>>>,
    chunk: Vec<u8>,
    remaining: u64,
    digest: Sha256,
}

impl ChunkCutter<'_> {
    fn copy(&mut self, mut bytes: &[u8]) -> Result<(), EvidenceWriteError> {
        while !bytes.is_empty() {
            let target = self.target();
            if self.chunk.len() == target {
                self.next_chunk()?;
                continue;
            }
            let take = (target - self.chunk.len()).min(bytes.len());
            self.digest.update(&bytes[..take]);
            self.chunk.extend_from_slice(&bytes[..take]);
            self.remaining -= take as u64;
            bytes = &bytes[take..];
        }
        Ok(())
    }

    /// The final length of the chunk being filled.
    fn target(&self) -> usize {
        if self.chunk.capacity() == 0 {
            0
        } else {
            (self.chunk.len() as u64 + self.remaining).min(EVIDENCE_CHUNK_BYTES) as usize
        }
    }

    fn next_chunk(&mut self) -> Result<(), EvidenceWriteError> {
        if !self.chunk.is_empty() {
            self.chunks.push(Arc::new(std::mem::take(&mut self.chunk)));
        }
        let length = self.remaining.min(EVIDENCE_CHUNK_BYTES) as usize;
        self.chunk
            .try_reserve_exact(length)
            .map_err(|_| EvidenceWriteError::Allocation)?;
        self.hold.reserve_unchecked(self.chunk.capacity() as u64);
        Ok(())
    }
}

/// Allocate `count` empty pages of exactly [`PAGE_BYTES`] capacity, or none.
fn allocate_pages(count: usize) -> Result<Vec<Vec<u8>>, EvidenceWriteError> {
    let mut pages = Vec::new();
    pages
        .try_reserve_exact(count)
        .map_err(|_| EvidenceWriteError::Allocation)?;
    for _ in 0..count {
        let mut page = Vec::new();
        page.try_reserve_exact(PAGE_BYTES)
            .map_err(|_| EvidenceWriteError::Allocation)?;
        pages.push(page);
    }
    Ok(pages)
}

/// The ledger bytes `pages` retain beyond the [`PAGE_BYTES`] each reserved.
fn excess_capacity(pages: &[Vec<u8>]) -> u64 {
    pages
        .iter()
        .map(|page| page.capacity().saturating_sub(PAGE_BYTES) as u64)
        .sum()
}

/// Freezes one Run's evidence segment (ADR-0181): its head once, plan phases
/// and metric lines in any order, then [`Self::finish`] with the end record.
/// Each line is one encoded record without its line feed; the writer adds
/// it. A caller writes records that hold no raw line feed, as
/// `serde_json::to_writer` guarantees.
///
/// The end record counts against the per-Run budget too, so a caller sizes
/// the metric section to leave room for it ([`Self::remaining_run_budget`]),
/// or discards the metric section before sealing when the end would not fit.
pub struct EvidenceSegmentWriter {
    hold: LedgerHold,
    run_budget_bytes: u64,
    /// The `head` record and its line feed, at exactly their length.
    head: Option<Vec<u8>>,
    plan: Section,
    metrics: Section,
}

impl fmt::Debug for EvidenceSegmentWriter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EvidenceSegmentWriter")
            .field("run_budget_bytes", &self.run_budget_bytes)
            .field("head_bytes", &self.head_bytes())
            .field("plan_bytes", &self.plan.bytes)
            .field("metric_bytes", &self.metrics.bytes)
            .field("held_bytes", &self.hold.bytes)
            .finish()
    }
}

impl EvidenceSegmentWriter {
    /// A writer on a ledger of its own, for engine tests and recordings. Its
    /// segment is never staged: a Job stages only a segment written by the
    /// writer its own context handed out.
    pub fn standalone(run_budget_bytes: u64, staged_limit_bytes: u64) -> Self {
        Self::on_ledger(
            StagedEvidenceLedger::new(staged_limit_bytes),
            run_budget_bytes,
        )
    }

    pub(crate) fn on_ledger(ledger: Arc<StagedEvidenceLedger>, run_budget_bytes: u64) -> Self {
        Self {
            hold: LedgerHold::new(ledger),
            run_budget_bytes,
            head: None,
            plan: Section::default(),
            metrics: Section::default(),
        }
    }

    /// The Run's frozen budget for every byte but the plan phases'.
    pub fn run_budget_bytes(&self) -> u64 {
        self.run_budget_bytes
    }

    /// What the per-Run budget has left for metric lines and the end record.
    pub fn remaining_run_budget(&self) -> u64 {
        self.run_budget_bytes.saturating_sub(self.budgeted_bytes())
    }

    /// The staged evidence limit metric pages are admitted against now.
    pub fn staged_limit_bytes(&self) -> u64 {
        self.hold.ledger.limit()
    }

    fn head_bytes(&self) -> u64 {
        self.head.as_ref().map_or(0, |head| head.len() as u64)
    }

    /// The bytes the per-Run budget has counted so far: the head and the
    /// metric section.
    fn budgeted_bytes(&self) -> u64 {
        self.head_bytes() + self.metrics.bytes
    }

    fn run_budget_refused(&self, more: u64) -> Option<EvidenceWriteError> {
        (self.budgeted_bytes().saturating_add(more) > self.run_budget_bytes).then_some(
            EvidenceWriteError::RunBudget {
                budget_bytes: self.run_budget_bytes,
            },
        )
    }

    /// The segment's `head` record, once: placed first however late it is
    /// written, and counted against the per-Run budget like every non-plan
    /// byte. It is reserved on the ledger without a check, as the plan is,
    /// since every segment keeps its head.
    pub fn write_head(&mut self, line: &[u8]) -> Result<(), EvidenceWriteError> {
        if self.head.is_some() {
            return Err(EvidenceWriteError::HeadAlreadyWritten);
        }
        let needed = line.len().saturating_add(1);
        if let Some(refused) = self.run_budget_refused(needed as u64) {
            return Err(refused);
        }
        let mut head = Vec::new();
        head.try_reserve_exact(needed)
            .map_err(|_| EvidenceWriteError::Allocation)?;
        head.extend_from_slice(line);
        head.push(b'\n');
        self.hold.reserve_unchecked(head.capacity() as u64);
        self.head = Some(head);
        Ok(())
    }

    /// One plan phase. It is never counted against the per-Run budget; its
    /// pages are reserved on the ledger without a check. Refused past
    /// [`MAX_EVIDENCE_PLAN_SECTION_BYTES`].
    pub fn write_plan_line(&mut self, line: &[u8]) -> Result<(), EvidenceWriteError> {
        let needed = line.len().saturating_add(1);
        if self.plan.bytes.saturating_add(needed as u64) > MAX_EVIDENCE_PLAN_SECTION_BYTES {
            return Err(EvidenceWriteError::PlanTooLarge);
        }
        let pages = allocate_pages(self.plan.pages_needed(needed))?;
        self.hold
            .reserve_unchecked((pages.len() * PAGE_BYTES) as u64 + excess_capacity(&pages));
        self.plan.append(line, pages);
        Ok(())
    }

    /// One metric-section line (an operator instance, an observation or a
    /// summary). Every byte counts against the per-Run budget, and each new
    /// page must fit the Worker's staged evidence limit.
    pub fn write_metric_line(&mut self, line: &[u8]) -> Result<(), EvidenceWriteError> {
        let needed = line.len().saturating_add(1);
        if let Some(refused) = self.run_budget_refused(needed as u64) {
            return Err(refused);
        }
        let count = self.metrics.pages_needed(needed);
        let reserved = (count * PAGE_BYTES) as u64;
        // A line that fits the room already held needs no new reservation,
        // even while what is staged stands above a lowered limit.
        if count > 0 && !self.hold.try_reserve(reserved) {
            return Err(EvidenceWriteError::StagingFull {
                limit_bytes: self.hold.ledger.limit(),
            });
        }
        let pages = match allocate_pages(count) {
            Ok(pages) => pages,
            Err(error) => {
                self.hold.release(reserved);
                return Err(error);
            }
        };
        self.hold.reserve_unchecked(excess_capacity(&pages));
        self.metrics.append(line, pages);
        Ok(())
    }

    /// The metric section's bytes, line feeds included.
    pub fn metric_bytes(&self) -> u64 {
        self.metrics.bytes
    }

    /// Drop the whole metric section and release its ledger bytes; the head
    /// and the plan phases are kept. Later metric lines start a new section.
    pub fn discard_metrics(&mut self) {
        let metrics = std::mem::take(&mut self.metrics);
        self.hold.release(metrics.capacity());
    }

    /// Seal the segment: the head, the plan phases, the metric section, then
    /// `end_line`, cut into exact chunks and hashed. A segment without its
    /// head is refused, and so is an end record the per-Run budget has no
    /// room left for; either way the writer is gone.
    pub fn finish(self, end_line: &[u8]) -> Result<SealedEvidenceSegment, EvidenceWriteError> {
        if self.head.is_none() {
            return Err(EvidenceWriteError::HeadMissing);
        }
        let end_bytes = end_line.len() as u64 + 1;
        if let Some(refused) = self.run_budget_refused(end_bytes) {
            return Err(refused);
        }
        let encoded_bytes = self.budgeted_bytes() + self.plan.bytes + end_bytes;
        let chunk_count = usize::try_from(encoded_bytes.div_ceil(EVIDENCE_CHUNK_BYTES))
            .ok()
            .filter(|count| u32::try_from(*count).is_ok())
            .ok_or(EvidenceWriteError::Allocation)?;
        let EvidenceSegmentWriter {
            mut hold,
            head,
            plan,
            metrics,
            ..
        } = self;
        let head = head.ok_or(EvidenceWriteError::HeadMissing)?;
        let mut chunks = Vec::new();
        chunks
            .try_reserve_exact(chunk_count)
            .map_err(|_| EvidenceWriteError::Allocation)?;
        let mut cutter = ChunkCutter {
            hold: &mut hold,
            chunks,
            chunk: Vec::new(),
            remaining: encoded_bytes,
            digest: Sha256::new(),
        };
        // The head and each section page are copied whole, then each and its
        // reservation go, so sealing holds at most about two pages more than
        // the segment.
        for page in std::iter::once(head).chain(plan.pages).chain(metrics.pages) {
            cutter.copy(&page)?;
            let capacity = page.capacity() as u64;
            drop(page);
            cutter.hold.release(capacity);
        }
        cutter.copy(end_line)?;
        cutter.copy(b"\n")?;
        let ChunkCutter {
            mut chunks,
            chunk,
            remaining,
            digest,
            ..
        } = cutter;
        if !chunk.is_empty() {
            chunks.push(Arc::new(chunk));
        }
        debug_assert_eq!(remaining, 0);
        debug_assert_eq!(chunks.len(), chunk_count);
        Ok(SealedEvidenceSegment {
            chunks,
            encoded_bytes,
            segment_sha256: digest.finalize().into(),
            hold,
        })
    }
}

/// One Run's sealed evidence segment: chunks of exactly
/// [`EVIDENCE_CHUNK_BYTES`] (the last shorter), the SHA-256 over the whole
/// segment, and the ledger bytes it holds until it is released or dropped.
pub struct SealedEvidenceSegment {
    chunks: Vec<Arc<Vec<u8>>>,
    encoded_bytes: u64,
    segment_sha256: [u8; 32],
    hold: LedgerHold,
}

impl fmt::Debug for SealedEvidenceSegment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SealedEvidenceSegment")
            .field("encoded_bytes", &self.encoded_bytes)
            .field("chunks", &self.chunks.len())
            .finish_non_exhaustive()
    }
}

impl SealedEvidenceSegment {
    pub fn encoded_bytes(&self) -> u64 {
        self.encoded_bytes
    }

    pub fn chunk_count(&self) -> u32 {
        self.chunks.len() as u32
    }

    pub fn segment_sha256(&self) -> &[u8] {
        &self.segment_sha256
    }

    /// Chunk `ordinal`, shared with every transfer of it.
    pub(crate) fn chunk(&self, ordinal: u32) -> Option<Arc<Vec<u8>>> {
        self.chunks.get(ordinal as usize).map(Arc::clone)
    }

    /// Whether this segment's bytes are held on `ledger`.
    pub(crate) fn held_on(&self, ledger: &Arc<StagedEvidenceLedger>) -> bool {
        Arc::ptr_eq(&self.hold.ledger, ledger)
    }

    #[cfg(test)]
    pub(crate) fn held_bytes(&self) -> u64 {
        self.hold.bytes
    }
}

/// What a Query adapter stages for its Run, once, before `execute` returns.
#[derive(Debug)]
pub struct QueryRunEvidence {
    pub segment: SealedEvidenceSegment,
    /// The terminal envelope of a Run that ends failed or canceled with
    /// this segment: its result is then the segment alone, beside a Results
    /// object of zero bytes. `None` beside a successful result, whose
    /// envelope stays `AdapterResult::query_run`.
    pub interrupted_run: Option<QueryRunEnvelopeV1>,
}

/// One Query Job's evidence deposit: the writer its context hands out once,
/// and the evidence its adapter stages once. The runtime closes it when the
/// adapter's outcome is final; a later stage is refused.
pub(crate) struct RunEvidenceSlot {
    ledger: Arc<StagedEvidenceLedger>,
    run_budget_bytes: u64,
    writer_taken: AtomicBool,
    deposit: Mutex<Deposit>,
}

enum Deposit {
    Open,
    Staged(Box<QueryRunEvidence>),
    Closed,
}

impl RunEvidenceSlot {
    pub(crate) fn new(ledger: Arc<StagedEvidenceLedger>, run_budget_bytes: u64) -> Self {
        Self {
            ledger,
            run_budget_bytes,
            writer_taken: AtomicBool::new(false),
            deposit: Mutex::new(Deposit::Open),
        }
    }

    pub(crate) fn writer(&self) -> Option<EvidenceSegmentWriter> {
        (!self.writer_taken.swap(true, Ordering::AcqRel)).then(|| {
            EvidenceSegmentWriter::on_ledger(Arc::clone(&self.ledger), self.run_budget_bytes)
        })
    }

    /// Keep `evidence` for the runtime; refused evidence is dropped, which
    /// releases its ledger bytes.
    pub(crate) fn stage(&self, evidence: QueryRunEvidence) -> Result<(), AdapterFailure> {
        if !evidence.segment.held_on(&self.ledger) {
            return Err(AdapterFailure::new("runEvidenceForeign", "query"));
        }
        let mut deposit = self.deposit.lock().unwrap_or_else(PoisonError::into_inner);
        match *deposit {
            Deposit::Open => {
                *deposit = Deposit::Staged(Box::new(evidence));
                Ok(())
            }
            Deposit::Staged(_) => Err(AdapterFailure::new("runEvidenceAlreadyStaged", "query")),
            Deposit::Closed => Err(AdapterFailure::new("runEvidenceUnavailable", "query")),
        }
    }

    /// Take what was staged and refuse every later stage.
    pub(crate) fn close(&self) -> Option<QueryRunEvidence> {
        let mut deposit = self.deposit.lock().unwrap_or_else(PoisonError::into_inner);
        match std::mem::replace(&mut *deposit, Deposit::Closed) {
            Deposit::Staged(evidence) => Some(*evidence),
            Deposit::Open | Deposit::Closed => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB_BYTES: usize = PAGE_BYTES;

    fn line(byte: u8, bytes: usize) -> Vec<u8> {
        vec![byte; bytes]
    }

    fn joined(segment: &SealedEvidenceSegment) -> Vec<u8> {
        (0..segment.chunk_count())
            .flat_map(|ordinal| segment.chunk(ordinal).unwrap().as_ref().clone())
            .collect()
    }

    fn expected(lines: &[&[u8]]) -> Vec<u8> {
        lines
            .iter()
            .flat_map(|line| line.iter().copied().chain(*b"\n"))
            .collect()
    }

    /// A segment of a head and an end record alone: `head\nend\n`.
    fn head_and_end(mut writer: EvidenceSegmentWriter) -> SealedEvidenceSegment {
        writer.write_head(b"head").unwrap();
        writer.finish(b"end").unwrap()
    }

    /// The head comes first and the plan phases next whatever order they
    /// were written in, then the metric section, then the end record; every
    /// chunk but the last is exactly 1 MiB, the digest covers the whole
    /// segment, and the ledger counts exactly the bytes the chunks retain.
    #[test]
    fn a_sealed_segment_orders_its_records_into_exact_chunks() {
        let ledger = StagedEvidenceLedger::new(64 * MIB);
        let mut writer = EvidenceSegmentWriter::on_ledger(Arc::clone(&ledger), 8 * MIB);
        let metric_one = line(b'm', MIB_BYTES - 3);
        let metric_two = line(b'n', 700_000);
        let head = br#"{"record":"head"}"#.to_vec();
        let phase = line(b'p', MIB_BYTES + 5);
        writer.write_metric_line(&metric_one).unwrap();
        writer.write_metric_line(&metric_two).unwrap();
        assert_eq!(writer.metric_bytes(), (MIB_BYTES - 2 + 700_001) as u64);
        writer.write_plan_line(&phase).unwrap();
        writer.write_head(&head).unwrap();
        // Two metric pages and two plan pages, reserved whole while
        // writing, and the head at exactly its length.
        assert_eq!(ledger.staged(), 4 * MIB + head.len() as u64 + 1);
        let end = br#"{"record":"end"}"#.to_vec();
        let segment = writer.finish(&end).unwrap();

        let bytes = expected(&[&head, &phase, &metric_one, &metric_two, &end].map(Vec::as_slice));
        assert_eq!(segment.encoded_bytes(), bytes.len() as u64);
        assert_eq!(
            segment.chunk_count() as usize,
            bytes.len().div_ceil(MIB_BYTES)
        );
        for ordinal in 0..segment.chunk_count() - 1 {
            assert_eq!(segment.chunk(ordinal).unwrap().len(), MIB_BYTES);
        }
        let last = segment.chunk(segment.chunk_count() - 1).unwrap();
        assert_eq!(last.len(), bytes.len() % MIB_BYTES);
        assert!(segment.chunk(segment.chunk_count()).is_none());
        assert_eq!(joined(&segment), bytes);
        assert_eq!(segment.segment_sha256(), Sha256::digest(&bytes).as_slice());
        // Sealed, the ledger counts what the chunks retain, no slack.
        let retained = (0..segment.chunk_count())
            .map(|ordinal| segment.chunk(ordinal).unwrap().capacity() as u64)
            .sum::<u64>();
        assert_eq!(retained, segment.encoded_bytes());
        assert_eq!(ledger.staged(), segment.encoded_bytes());
        assert_eq!(segment.held_bytes(), segment.encoded_bytes());
        drop(segment);
        assert_eq!(ledger.staged(), 0);
    }

    /// The per-Run budget counts every byte but the plan phases': the head,
    /// each metric line and the end record (ADR-0181 decision 4). A line
    /// past it is refused whole, and discarding the metric section keeps no
    /// truncated subset while the head and the plan survive.
    #[test]
    fn the_run_budget_counts_every_byte_but_the_plan_phases() {
        let ledger = StagedEvidenceLedger::new(64 * MIB);
        let mut writer = EvidenceSegmentWriter::on_ledger(Arc::clone(&ledger), 100);
        assert_eq!(writer.run_budget_bytes(), 100);
        writer.write_head(b"head").unwrap();
        writer.write_plan_line(&line(b'p', 500)).unwrap();
        assert_eq!(writer.remaining_run_budget(), 95);
        writer.write_metric_line(&line(b'a', 59)).unwrap();
        assert_eq!(writer.metric_bytes(), 60);
        assert_eq!(writer.remaining_run_budget(), 35);
        // 65 + 36 would pass the budget by one byte.
        assert_eq!(
            writer.write_metric_line(&line(b'b', 35)),
            Err(EvidenceWriteError::RunBudget { budget_bytes: 100 })
        );
        assert_eq!(writer.metric_bytes(), 60);
        writer.write_metric_line(&line(b'c', 30)).unwrap();
        assert_eq!(writer.remaining_run_budget(), 4);
        let held = ledger.staged();
        writer.discard_metrics();
        assert_eq!(writer.metric_bytes(), 0);
        assert_eq!(writer.remaining_run_budget(), 95);
        assert_eq!(ledger.staged(), held - MIB);
        let segment = writer.finish(b"end").unwrap();
        assert_eq!(
            joined(&segment),
            expected(&[b"head", &line(b'p', 500), b"end"])
        );
        assert_eq!(ledger.staged(), segment.encoded_bytes());
        drop(segment);
        assert_eq!(ledger.staged(), 0);

        // An end record the budget has no room for is refused, and so is a
        // head larger than the whole budget.
        let mut full = EvidenceSegmentWriter::on_ledger(Arc::clone(&ledger), 100);
        full.write_head(b"head").unwrap();
        full.write_metric_line(&line(b'a', 89)).unwrap();
        assert_eq!(full.remaining_run_budget(), 5);
        assert_eq!(
            full.finish(b"record").unwrap_err(),
            EvidenceWriteError::RunBudget { budget_bytes: 100 }
        );
        assert_eq!(ledger.staged(), 0);
        let mut small = EvidenceSegmentWriter::on_ledger(Arc::clone(&ledger), 4);
        assert_eq!(
            small.write_head(b"head"),
            Err(EvidenceWriteError::RunBudget { budget_bytes: 4 })
        );
        assert_eq!(ledger.staged(), 0);
    }

    /// A segment has exactly one head: a second is refused, and a segment
    /// without one cannot be sealed.
    #[test]
    fn a_segment_has_one_head_and_cannot_be_sealed_without_it() {
        assert_eq!(
            EvidenceSegmentWriter::standalone(MIB, MIB)
                .finish(b"end")
                .unwrap_err(),
            EvidenceWriteError::HeadMissing
        );
        let mut writer = EvidenceSegmentWriter::standalone(MIB, 8 * MIB);
        writer.write_plan_line(b"phase").unwrap();
        writer.write_metric_line(b"metric").unwrap();
        writer.write_head(b"head").unwrap();
        assert_eq!(
            writer.write_head(b"again"),
            Err(EvidenceWriteError::HeadAlreadyWritten)
        );
        assert_eq!(writer.remaining_run_budget(), MIB - 5 - 7);
        assert_eq!(
            joined(&writer.finish(b"end").unwrap()),
            b"head\nphase\nmetric\nend\n"
        );
    }

    /// Metric pages are admitted against the Worker's limit in 1 MiB steps:
    /// a line whose pages do not fit is refused whole, a line that fits the
    /// room already held needs no new page, and the head and the plan are
    /// never refused.
    #[test]
    fn staged_evidence_admits_metric_pages_and_never_refuses_the_head_or_plan() {
        let ledger = StagedEvidenceLedger::new(2 * MIB);
        let mut writer = EvidenceSegmentWriter::on_ledger(Arc::clone(&ledger), 64 * MIB);
        assert_eq!(writer.staged_limit_bytes(), 2 * MIB);
        writer
            .write_metric_line(&line(b'a', MIB_BYTES + 10))
            .unwrap();
        assert_eq!(ledger.staged(), 2 * MIB);
        // Room left in the second page needs no reservation.
        writer.write_metric_line(&line(b'b', 1_000)).unwrap();
        assert_eq!(ledger.staged(), 2 * MIB);
        assert_eq!(
            writer.write_metric_line(&line(b'c', MIB_BYTES)),
            Err(EvidenceWriteError::StagingFull {
                limit_bytes: 2 * MIB
            })
        );
        assert_eq!(writer.metric_bytes(), (MIB_BYTES + 11 + 1_001) as u64);
        assert_eq!(ledger.staged(), 2 * MIB);
        // The head and the plan are reserved past the limit.
        writer.write_head(b"head").unwrap();
        writer.write_plan_line(&line(b'p', 10)).unwrap();
        let held = 3 * MIB + 5;
        assert_eq!(ledger.staged(), held);
        // Raising the limit admits later pages; lowering it evicts nothing.
        ledger.set_limit(held + MIB);
        writer.write_metric_line(&line(b'd', MIB_BYTES)).unwrap();
        assert_eq!(ledger.staged(), held + MIB);
        ledger.set_limit(MIB);
        assert_eq!(ledger.staged(), held + MIB);
        assert_eq!(
            writer.write_metric_line(&line(b'e', MIB_BYTES)),
            Err(EvidenceWriteError::StagingFull { limit_bytes: MIB })
        );
        let segment = writer.finish(b"end").unwrap();
        assert_eq!(ledger.staged(), segment.encoded_bytes());
        assert!(ledger.staged() > ledger.limit());
        // Another writer on the lowered limit is refused, yet the staged
        // segment stays.
        let mut other = EvidenceSegmentWriter::on_ledger(Arc::clone(&ledger), 64 * MIB);
        assert_eq!(
            other.write_metric_line(b"x"),
            Err(EvidenceWriteError::StagingFull { limit_bytes: MIB })
        );
        drop(other);
        drop(segment);
        assert_eq!(ledger.staged(), 0);
    }

    /// The plan phases are bounded on their own; the head and the end record
    /// are the per-Run budget's, not the plan's.
    #[test]
    fn the_plan_phases_are_bounded_on_their_own() {
        let ledger = StagedEvidenceLedger::new(MIB);
        let cap = MAX_EVIDENCE_PLAN_SECTION_BYTES as usize;
        let mut writer = EvidenceSegmentWriter::on_ledger(Arc::clone(&ledger), MIB);
        assert_eq!(
            writer.write_plan_line(&line(b'p', cap)),
            Err(EvidenceWriteError::PlanTooLarge)
        );
        assert_eq!(ledger.staged(), 0);
        writer.write_plan_line(&line(b'p', cap - 1)).unwrap();
        // The plan's pages were reserved past the 1 MiB limit.
        assert_eq!(ledger.staged(), MAX_EVIDENCE_PLAN_SECTION_BYTES);
        assert_eq!(
            writer.write_plan_line(b""),
            Err(EvidenceWriteError::PlanTooLarge)
        );
        writer.write_head(b"head").unwrap();
        let segment = writer.finish(b"end").unwrap();
        assert_eq!(segment.encoded_bytes(), MAX_EVIDENCE_PLAN_SECTION_BYTES + 9);
        assert_eq!(segment.chunk_count(), 17);
        assert_eq!(ledger.staged(), segment.encoded_bytes());
    }

    /// A writer dropped before sealing releases what it held.
    #[test]
    fn a_dropped_writer_releases_its_pages() {
        let ledger = StagedEvidenceLedger::new(8 * MIB);
        let mut writer = EvidenceSegmentWriter::on_ledger(Arc::clone(&ledger), 8 * MIB);
        writer.write_head(b"head").unwrap();
        writer.write_plan_line(b"phase").unwrap();
        writer
            .write_metric_line(&line(b'm', 3 * MIB_BYTES))
            .unwrap();
        assert_eq!(ledger.staged(), 5 * MIB + 5);
        drop(writer);
        assert_eq!(ledger.staged(), 0);
    }

    /// A segment of exactly whole chunks has no short last chunk.
    #[test]
    fn a_segment_of_whole_chunks_ends_on_a_full_chunk() {
        let mut writer = EvidenceSegmentWriter::standalone(8 * MIB, 8 * MIB);
        writer.write_head(&line(b'h', 9)).unwrap();
        writer.write_plan_line(&line(b'p', MIB_BYTES - 11)).unwrap();
        let segment = writer.finish(&line(b'e', MIB_BYTES - 1)).unwrap();
        assert_eq!(segment.encoded_bytes(), 2 * MIB);
        assert_eq!(segment.chunk_count(), 2);
        assert_eq!(segment.chunk(1).unwrap().len(), MIB_BYTES);
        assert_eq!(segment.held_bytes(), 2 * MIB);
    }

    /// The slot hands out one writer and keeps one staged deposit; a
    /// segment of another ledger, a second stage and a stage after the
    /// runtime closed the slot are refused, and refused evidence is dropped.
    #[test]
    fn a_run_evidence_slot_hands_out_one_writer_and_keeps_one_deposit() {
        let ledger = StagedEvidenceLedger::new(8 * MIB);
        let slot = RunEvidenceSlot::new(Arc::clone(&ledger), DEFAULT_RUN_METRICS_BUDGET_BYTES);
        let writer = slot.writer().unwrap();
        assert!(slot.writer().is_none());
        assert_eq!(writer.run_budget_bytes(), DEFAULT_RUN_METRICS_BUDGET_BYTES);
        let segment = head_and_end(writer);

        let foreign = head_and_end(EvidenceSegmentWriter::standalone(MIB, MIB));
        assert_eq!(
            slot.stage(QueryRunEvidence {
                segment: foreign,
                interrupted_run: None,
            })
            .unwrap_err()
            .code,
            "runEvidenceForeign"
        );
        slot.stage(QueryRunEvidence {
            segment,
            interrupted_run: None,
        })
        .unwrap();
        let second = head_and_end(EvidenceSegmentWriter::on_ledger(Arc::clone(&ledger), MIB));
        assert_eq!(ledger.staged(), 9 + 9);
        assert_eq!(
            slot.stage(QueryRunEvidence {
                segment: second,
                interrupted_run: None,
            })
            .unwrap_err()
            .code,
            "runEvidenceAlreadyStaged"
        );
        assert_eq!(ledger.staged(), 9);
        let staged = slot.close().unwrap();
        assert_eq!(staged.segment.encoded_bytes(), 9);
        assert!(slot.close().is_none());
        let late = head_and_end(EvidenceSegmentWriter::on_ledger(Arc::clone(&ledger), MIB));
        assert_eq!(
            slot.stage(QueryRunEvidence {
                segment: late,
                interrupted_run: None,
            })
            .unwrap_err()
            .code,
            "runEvidenceUnavailable"
        );
        drop(staged);
        assert_eq!(ledger.staged(), 0);
    }
}
