//! Staged Run Evidence (ADR-0181): the Worker-wide ledger that bounds every
//! evidence segment waiting to be fetched, the writer that seals one Run's
//! segment under its per-Run budget, and the sealed segment the runtime
//! serves by chunk.
//!
//! A segment is NDJSON, one record per line: its `head`, the plan phases it
//! keeps, the metric section (operator instances, observations, summaries)
//! and its `end`, in that order. Every byte but the plan phases' counts
//! against the per-Run budget (ADR-0181 decision 4): the head, each metric
//! line and the end record, line feeds included. The plan phases are never
//! counted there; they are bounded together at
//! [`MAX_EVIDENCE_PLAN_SECTION_BYTES`] instead.
//!
//! The Worker's staged evidence limit counts every byte of every sealed
//! segment — its head, plan phases, metric section and end — and is never
//! passed: a segment is sealed only when the ledger admits all of its bytes
//! at once, and a refused segment reserves nothing, so its writer can seal a
//! smaller one instead (without its metrics, with fewer plan phases).
//! Nothing is reserved at a Job's admission: the limit never turns a
//! submission away, and lowering it evicts no staged segment (later ones
//! must fit beneath it again).
//!
//! Sealing writes the records straight into chunks of exactly
//! [`EVIDENCE_CHUNK_BYTES`] (the last one shorter), each allocated at its
//! final length once the ledger admitted the segment: the ledger counts
//! exactly the bytes the chunks retain, and dropping the sealed segment
//! releases them. What a writer holds before it seals — its caller's
//! records — is the Run's working memory, bounded by the per-Run budget and
//! the plan phases' bound, and not yet staged.

use std::fmt;
use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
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
    // One Run at the default budget fits the default pool beside its plan
    // phases (ADR-0183).
    assert!(
        DEFAULT_RUN_METRICS_BUDGET_BYTES
            + prisena_format_plugin_contract::STAGED_EVIDENCE_HEADROOM_MIB * MIB
            <= DEFAULT_STAGED_EVIDENCE_LIMIT_BYTES
    );
};

/// Every staged evidence byte of one Worker: the chunks of sealed segments
/// not yet released. A segment is admitted whole or not at all, so what is
/// staged stays within the limit, except after the limit was lowered beneath
/// it: nothing staged is evicted, and nothing more is admitted until enough
/// is released.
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

    /// What the ledger admits now: its limit less what is staged.
    pub(crate) fn room(&self) -> u64 {
        self.limit().saturating_sub(self.staged())
    }

    /// A new limit applies to later segments; nothing staged is evicted.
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

    fn release(&self, bytes: u64) {
        let _ = self
            .staged
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |staged| {
                Some(staged.saturating_sub(bytes))
            });
    }
}

/// The ledger bytes one sealed segment holds; dropping it releases them, so
/// a segment sealed by an adapter that then fails or panics leaks nothing.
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
}

impl Drop for LedgerHold {
    fn drop(&mut self) {
        self.ledger.release(self.bytes);
    }
}

/// Why a line or a seal was refused. A refused line or seal kept nothing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvidenceWriteError {
    /// The head, the metric section and the end record would pass the Run's
    /// frozen budget.
    RunBudget { budget_bytes: u64 },
    /// The Worker's staged evidence limit cannot admit the whole segment.
    StagingFull { limit_bytes: u64 },
    /// The plan phases would pass [`MAX_EVIDENCE_PLAN_SECTION_BYTES`].
    PlanTooLarge,
    /// The segment already has its head.
    HeadAlreadyWritten,
    /// A segment cannot be sealed without its head.
    HeadMissing,
    /// A chunk could not be allocated, or the metric section does not end
    /// its last record with a line feed.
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
            Self::Allocation => formatter.write_str("an evidence chunk could not be allocated"),
        }
    }
}

impl std::error::Error for EvidenceWriteError {}

/// The records of one segment, in segment order, as a writer seals them.
/// Each record but the metric section's is given without its line feed; the
/// writer adds it. A caller writes records that hold no raw line feed, as
/// `serde_json::to_writer` guarantees.
#[derive(Clone, Copy, Debug)]
pub struct EvidenceSegmentParts<'a> {
    /// The `head` record.
    pub head: &'a [u8],
    /// The plan phases the segment keeps, in the executor's order.
    pub plan_phases: &'a [&'a [u8]],
    /// The metric section: the operator, observation and summary records,
    /// each followed by its line feed; empty when the segment keeps none.
    pub metrics: &'a [u8],
    /// The `end` record.
    pub end: &'a [u8],
}

impl EvidenceSegmentParts<'_> {
    /// The plan phases' bytes, line feeds included.
    pub fn plan_bytes(&self) -> u64 {
        self.plan_phases
            .iter()
            .map(|phase| phase.len() as u64 + 1)
            .sum()
    }

    /// The bytes the per-Run budget counts: the head, the metric section
    /// and the end, line feeds included.
    pub fn budgeted_bytes(&self) -> u64 {
        self.head.len() as u64 + 1 + self.metrics.len() as u64 + self.end.len() as u64 + 1
    }

    /// The whole segment's bytes: what the staged evidence must admit.
    pub fn encoded_bytes(&self) -> u64 {
        self.budgeted_bytes() + self.plan_bytes()
    }
}

/// The sealed chunks being cut: each is allocated at exactly its final
/// length, so the ledger counts what it retains.
struct ChunkCutter<'a> {
    hold: &'a mut LedgerHold,
    chunks: Vec<Arc<Vec<u8>>>,
    chunk: Vec<u8>,
    /// The final length of the chunk being filled.
    target: usize,
    /// The segment's bytes not yet copied.
    remaining: u64,
    digest: Sha256,
}

impl ChunkCutter<'_> {
    fn copy(&mut self, mut bytes: &[u8]) -> Result<(), EvidenceWriteError> {
        while !bytes.is_empty() {
            if self.chunk.len() == self.target {
                self.next_chunk()?;
            }
            let take = (self.target - self.chunk.len()).min(bytes.len());
            self.digest.update(&bytes[..take]);
            self.chunk.extend_from_slice(&bytes[..take]);
            self.remaining -= take as u64;
            bytes = &bytes[take..];
        }
        Ok(())
    }

    fn next_chunk(&mut self) -> Result<(), EvidenceWriteError> {
        if !self.chunk.is_empty() {
            self.chunks.push(Arc::new(std::mem::take(&mut self.chunk)));
        }
        let length = self.remaining.min(EVIDENCE_CHUNK_BYTES) as usize;
        let mut chunk = Vec::new();
        chunk
            .try_reserve_exact(length)
            .map_err(|_| EvidenceWriteError::Allocation)?;
        // The ledger admitted the segment's length; an allocation that
        // retains more must be admitted as well, or it is not held.
        let excess = (chunk.capacity() - length) as u64;
        if excess > 0 && !self.hold.try_reserve(excess) {
            return Err(EvidenceWriteError::Allocation);
        }
        self.chunk = chunk;
        self.target = length;
        Ok(())
    }
}

/// Freezes one Run's evidence segment (ADR-0181): [`Self::seal`] writes a
/// whole segment from its records under the per-Run budget, the plan
/// phases' bound and the Worker's staged evidence limit, reserving exactly
/// its bytes or nothing. A writer may seal more than one candidate — a
/// smaller segment after a larger one was refused or let go — and its Job
/// stages one.
///
/// The incremental methods ([`Self::write_head`], [`Self::write_plan_line`],
/// [`Self::write_metric_line`], [`Self::finish`]) hold the records in the
/// writer, check the per-Run budget and the plan phases' bound as each
/// arrives, and seal once at the end; nothing is staged before that.
pub struct EvidenceSegmentWriter {
    ledger: Arc<StagedEvidenceLedger>,
    run_budget_bytes: u64,
    /// The `head` record, without its line feed.
    head: Option<Vec<u8>>,
    plan: Vec<Vec<u8>>,
    plan_bytes: u64,
    /// Metric records, each followed by its line feed.
    metrics: Vec<u8>,
}

impl fmt::Debug for EvidenceSegmentWriter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EvidenceSegmentWriter")
            .field("run_budget_bytes", &self.run_budget_bytes)
            .field("head_bytes", &self.head_bytes())
            .field("plan_bytes", &self.plan_bytes)
            .field("metric_bytes", &self.metrics.len())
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
            ledger,
            run_budget_bytes,
            head: None,
            plan: Vec::new(),
            plan_bytes: 0,
            metrics: Vec::new(),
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

    /// The staged evidence limit segments are admitted against now.
    pub fn staged_limit_bytes(&self) -> u64 {
        self.ledger.limit()
    }

    /// The bytes the Worker's staged evidence admits now: its limit less
    /// what is staged. Another Run may take them first; a seal decides.
    pub fn staged_room_bytes(&self) -> u64 {
        self.ledger.room()
    }

    fn head_bytes(&self) -> u64 {
        self.head.as_ref().map_or(0, |head| head.len() as u64 + 1)
    }

    /// The bytes the per-Run budget has counted so far: the head and the
    /// metric section.
    fn budgeted_bytes(&self) -> u64 {
        self.head_bytes() + self.metrics.len() as u64
    }

    fn run_budget_refused(&self, budgeted: u64) -> Option<EvidenceWriteError> {
        (budgeted > self.run_budget_bytes).then_some(EvidenceWriteError::RunBudget {
            budget_bytes: self.run_budget_bytes,
        })
    }

    /// Seal `parts` into one segment: its head, plan phases, metric section
    /// and end, in that order, cut into exact chunks and hashed. Refused —
    /// with nothing reserved — when the head, metric section and end would
    /// pass the per-Run budget, the plan phases their bound, or the whole
    /// segment what the Worker's staged evidence admits.
    pub fn seal(
        &self,
        parts: &EvidenceSegmentParts<'_>,
    ) -> Result<SealedEvidenceSegment, EvidenceWriteError> {
        if let Some(refused) = self.run_budget_refused(parts.budgeted_bytes()) {
            return Err(refused);
        }
        if parts.plan_bytes() > MAX_EVIDENCE_PLAN_SECTION_BYTES {
            return Err(EvidenceWriteError::PlanTooLarge);
        }
        if parts.metrics.last().is_some_and(|byte| *byte != b'\n') {
            return Err(EvidenceWriteError::Allocation);
        }
        let encoded_bytes = parts.encoded_bytes();
        let chunk_count = usize::try_from(encoded_bytes.div_ceil(EVIDENCE_CHUNK_BYTES))
            .ok()
            .filter(|count| u32::try_from(*count).is_ok())
            .ok_or(EvidenceWriteError::Allocation)?;
        let mut hold = LedgerHold::new(Arc::clone(&self.ledger));
        if !hold.try_reserve(encoded_bytes) {
            return Err(EvidenceWriteError::StagingFull {
                limit_bytes: self.ledger.limit(),
            });
        }
        let mut chunks = Vec::new();
        chunks
            .try_reserve_exact(chunk_count)
            .map_err(|_| EvidenceWriteError::Allocation)?;
        let mut cutter = ChunkCutter {
            hold: &mut hold,
            chunks,
            chunk: Vec::new(),
            target: 0,
            remaining: encoded_bytes,
            digest: Sha256::new(),
        };
        cutter.copy(parts.head)?;
        cutter.copy(b"\n")?;
        for phase in parts.plan_phases {
            cutter.copy(phase)?;
            cutter.copy(b"\n")?;
        }
        cutter.copy(parts.metrics)?;
        cutter.copy(parts.end)?;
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

    /// The segment's `head` record, once: placed first however late it is
    /// written, and counted against the per-Run budget like every non-plan
    /// byte.
    pub fn write_head(&mut self, line: &[u8]) -> Result<(), EvidenceWriteError> {
        if self.head.is_some() {
            return Err(EvidenceWriteError::HeadAlreadyWritten);
        }
        let needed = line.len() as u64 + 1;
        if let Some(refused) = self.run_budget_refused(self.budgeted_bytes() + needed) {
            return Err(refused);
        }
        let mut head = Vec::new();
        head.try_reserve_exact(line.len())
            .map_err(|_| EvidenceWriteError::Allocation)?;
        head.extend_from_slice(line);
        self.head = Some(head);
        Ok(())
    }

    /// One plan phase, in order. It is never counted against the per-Run
    /// budget. Refused past [`MAX_EVIDENCE_PLAN_SECTION_BYTES`].
    pub fn write_plan_line(&mut self, line: &[u8]) -> Result<(), EvidenceWriteError> {
        let needed = line.len() as u64 + 1;
        if self.plan_bytes.saturating_add(needed) > MAX_EVIDENCE_PLAN_SECTION_BYTES {
            return Err(EvidenceWriteError::PlanTooLarge);
        }
        let mut phase = Vec::new();
        phase
            .try_reserve_exact(line.len())
            .map_err(|_| EvidenceWriteError::Allocation)?;
        phase.extend_from_slice(line);
        self.plan
            .try_reserve(1)
            .map_err(|_| EvidenceWriteError::Allocation)?;
        self.plan.push(phase);
        self.plan_bytes += needed;
        Ok(())
    }

    /// One metric-section line (an operator instance, an observation or a
    /// summary). Every byte counts against the per-Run budget.
    pub fn write_metric_line(&mut self, line: &[u8]) -> Result<(), EvidenceWriteError> {
        let needed = line.len() as u64 + 1;
        if let Some(refused) = self.run_budget_refused(self.budgeted_bytes() + needed) {
            return Err(refused);
        }
        self.metrics
            .try_reserve(line.len() + 1)
            .map_err(|_| EvidenceWriteError::Allocation)?;
        self.metrics.extend_from_slice(line);
        self.metrics.push(b'\n');
        Ok(())
    }

    /// The metric section's bytes, line feeds included.
    pub fn metric_bytes(&self) -> u64 {
        self.metrics.len() as u64
    }

    /// Drop the whole metric section; the head and the plan phases are
    /// kept. Later metric lines start a new section.
    pub fn discard_metrics(&mut self) {
        self.metrics = Vec::new();
    }

    /// Seal what was written, then `end_line` ([`Self::seal`]). A segment
    /// without its head is refused; either way the writer is gone.
    pub fn finish(self, end_line: &[u8]) -> Result<SealedEvidenceSegment, EvidenceWriteError> {
        let head = self
            .head
            .as_deref()
            .ok_or(EvidenceWriteError::HeadMissing)?;
        let plan_phases = self.plan.iter().map(Vec::as_slice).collect::<Vec<_>>();
        self.seal(&EvidenceSegmentParts {
            head,
            plan_phases: &plan_phases,
            metrics: &self.metrics,
            end: end_line,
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
    pub fn chunk(&self, ordinal: u32) -> Option<Arc<Vec<u8>>> {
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

const CAPTURE_OPEN: u8 = 0;
const CAPTURE_KEPT: u8 = 1;
const CAPTURE_FENCED: u8 = 2;

/// The one Worker-local claim at which a succeeded Query Run's runtime
/// metrics capture and its reader's cancel race (ADR-0180 decisions 10–11),
/// as a Generation's publication and its cancel do: the reader's cancel
/// fences the capture unless the Run already kept it, and a Run keeps it
/// only unless the cancel came first. A cancel after the Results are in
/// therefore either stops the capture (`notKept`, canceled while keeping)
/// or arrives after it was kept and is too late, never both.
#[derive(Debug, Default)]
pub(crate) struct RunCaptureControl {
    state: AtomicU8,
}

impl RunCaptureControl {
    /// The reader's cancel: true when the capture is now fenced, false when
    /// the Run had already kept it.
    pub(crate) fn fence(&self) -> bool {
        match self.state.compare_exchange(
            CAPTURE_OPEN,
            CAPTURE_FENCED,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => true,
            Err(state) => state == CAPTURE_FENCED,
        }
    }

    /// Keep the capture: true unless the reader's cancel fenced it first.
    pub(crate) fn keep(&self) -> bool {
        match self.state.compare_exchange(
            CAPTURE_OPEN,
            CAPTURE_KEPT,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => true,
            Err(state) => state == CAPTURE_KEPT,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB_BYTES: usize = EVIDENCE_CHUNK_BYTES as usize;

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

    /// The parts of one segment: a head, one plan phase of `plan` bytes and
    /// one metric record of `metrics` bytes (none for 0), and an end.
    struct Parts {
        plan: Vec<u8>,
        metrics: Vec<u8>,
    }

    impl Parts {
        fn new(plan: usize, metrics: usize) -> Self {
            let mut metric_section = Vec::new();
            if metrics > 0 {
                metric_section = line(b'm', metrics);
                metric_section.push(b'\n');
            }
            Self {
                plan: line(b'p', plan),
                metrics: metric_section,
            }
        }

        fn seal(
            &self,
            writer: &EvidenceSegmentWriter,
        ) -> Result<SealedEvidenceSegment, EvidenceWriteError> {
            writer.seal(&EvidenceSegmentParts {
                head: b"head",
                plan_phases: &[&self.plan],
                metrics: &self.metrics,
                end: b"end",
            })
        }

        /// The segment's bytes: head, phase, metrics and end with line feeds.
        fn bytes(&self) -> u64 {
            5 + self.plan.len() as u64 + 1 + self.metrics.len() as u64 + 4
        }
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
        // Nothing is staged before the segment is sealed.
        assert_eq!(ledger.staged(), 0);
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
        writer.discard_metrics();
        assert_eq!(writer.metric_bytes(), 0);
        assert_eq!(writer.remaining_run_budget(), 95);
        let segment = writer.finish(b"end").unwrap();
        assert_eq!(
            joined(&segment),
            expected(&[b"head", &line(b'p', 500), b"end"])
        );
        assert_eq!(ledger.staged(), segment.encoded_bytes());
        drop(segment);
        assert_eq!(ledger.staged(), 0);

        // An end record the budget has no room for is refused, and so is a
        // head larger than the whole budget; neither reserves anything.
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

    /// Finding 2 of the acceptance review: the Worker's staged evidence
    /// counts every byte of every pending segment — head, plan phases,
    /// metric section and end — and is never passed. Several segments
    /// pending at once fill it exactly to its limit; the next one, a single
    /// byte over, is refused whole and reserves nothing, so its writer can
    /// seal a smaller one (here without its metrics) in what remains.
    #[test]
    fn several_pending_segments_never_pass_the_staged_evidence_limit() {
        let limit = 4 * MIB;
        let ledger = StagedEvidenceLedger::new(limit);
        let writer = || EvidenceSegmentWriter::on_ledger(Arc::clone(&ledger), 64 * MIB);
        // Two segments of plan phases alone and one with metrics.
        let first = Parts::new(MIB_BYTES, 0).seal(&writer()).unwrap();
        let second = Parts::new(MIB_BYTES / 2, 0).seal(&writer()).unwrap();
        let third_parts = Parts::new(1_000, MIB_BYTES);
        let third = third_parts.seal(&writer()).unwrap();
        let pending = first.encoded_bytes() + second.encoded_bytes() + third.encoded_bytes();
        assert_eq!(ledger.staged(), pending);
        // The last segment fills the limit to the byte.
        let room = limit - pending;
        assert_eq!(writer().staged_room_bytes(), room);
        let exact = Parts::new(room as usize - 10, 0);
        assert_eq!(exact.bytes(), room);
        let over = Parts::new(room as usize - 9, 0);
        assert_eq!(
            over.seal(&writer()).unwrap_err(),
            EvidenceWriteError::StagingFull { limit_bytes: limit }
        );
        assert_eq!(ledger.staged(), pending);
        let last = exact.seal(&writer()).unwrap();
        assert_eq!(ledger.staged(), limit);
        // Full: even a segment of a head and an end is refused, and the
        // metrics of a Run cannot be staged until a segment is released.
        assert_eq!(
            head_and_end_refused(&writer()),
            EvidenceWriteError::StagingFull { limit_bytes: limit }
        );
        assert_eq!(ledger.staged(), limit);
        drop(second);
        let metrics = Parts::new(1_000, MIB_BYTES);
        let metric_writer = writer();
        assert_eq!(
            metrics.seal(&metric_writer).unwrap_err(),
            EvidenceWriteError::StagingFull { limit_bytes: limit }
        );
        let plan_only = Parts::new(1_000, 0).seal(&metric_writer).unwrap();
        assert!(ledger.staged() <= limit);
        assert_eq!(
            ledger.staged(),
            first.encoded_bytes()
                + third.encoded_bytes()
                + last.encoded_bytes()
                + plan_only.encoded_bytes()
        );
        drop((first, third, last, plan_only));
        assert_eq!(ledger.staged(), 0);
    }

    /// Lowering the limit beneath what is staged evicts nothing, and admits
    /// nothing more until enough is released; raising it admits again.
    #[test]
    fn a_lowered_limit_evicts_nothing_and_admits_nothing_beneath_it() {
        let ledger = StagedEvidenceLedger::new(8 * MIB);
        let writer = EvidenceSegmentWriter::on_ledger(Arc::clone(&ledger), 64 * MIB);
        let staged = Parts::new(2 * MIB_BYTES, MIB_BYTES).seal(&writer).unwrap();
        let held = staged.encoded_bytes();
        ledger.set_limit(MIB);
        assert_eq!(writer.staged_limit_bytes(), MIB);
        assert_eq!(ledger.staged(), held);
        assert_eq!(writer.staged_room_bytes(), 0);
        assert_eq!(
            head_and_end_refused(&writer),
            EvidenceWriteError::StagingFull { limit_bytes: MIB }
        );
        ledger.set_limit(held + 9);
        let small = writer
            .seal(&EvidenceSegmentParts {
                head: b"head",
                plan_phases: &[],
                metrics: &[],
                end: b"end",
            })
            .unwrap();
        assert_eq!(ledger.staged(), held + 9);
        assert_eq!(ledger.staged(), ledger.limit());
        drop((staged, small));
        assert_eq!(ledger.staged(), 0);
    }

    fn head_and_end_refused(writer: &EvidenceSegmentWriter) -> EvidenceWriteError {
        writer
            .seal(&EvidenceSegmentParts {
                head: b"head",
                plan_phases: &[],
                metrics: &[],
                end: b"end",
            })
            .unwrap_err()
    }

    /// The plan phases are bounded on their own; the head and the end record
    /// are the per-Run budget's, not the plan's.
    #[test]
    fn the_plan_phases_are_bounded_on_their_own() {
        let ledger = StagedEvidenceLedger::new(64 * MIB);
        let cap = MAX_EVIDENCE_PLAN_SECTION_BYTES as usize;
        let mut writer = EvidenceSegmentWriter::on_ledger(Arc::clone(&ledger), MIB);
        assert_eq!(
            writer.write_plan_line(&line(b'p', cap)),
            Err(EvidenceWriteError::PlanTooLarge)
        );
        writer.write_plan_line(&line(b'p', cap - 1)).unwrap();
        assert_eq!(
            writer.write_plan_line(b""),
            Err(EvidenceWriteError::PlanTooLarge)
        );
        let oversized = line(b'p', cap);
        assert_eq!(
            writer
                .seal(&EvidenceSegmentParts {
                    head: b"head",
                    plan_phases: &[&oversized],
                    metrics: &[],
                    end: b"end",
                })
                .unwrap_err(),
            EvidenceWriteError::PlanTooLarge
        );
        assert_eq!(ledger.staged(), 0);
        writer.write_head(b"head").unwrap();
        let segment = writer.finish(b"end").unwrap();
        assert_eq!(segment.encoded_bytes(), MAX_EVIDENCE_PLAN_SECTION_BYTES + 9);
        assert_eq!(segment.chunk_count(), 17);
        assert_eq!(ledger.staged(), segment.encoded_bytes());
    }

    /// A metric section whose last record has no line feed is refused.
    #[test]
    fn a_metric_section_ends_its_last_record_with_a_line_feed() {
        let writer = EvidenceSegmentWriter::standalone(MIB, MIB);
        assert_eq!(
            writer
                .seal(&EvidenceSegmentParts {
                    head: b"head",
                    plan_phases: &[],
                    metrics: b"{}\n{}",
                    end: b"end",
                })
                .unwrap_err(),
            EvidenceWriteError::Allocation
        );
    }

    /// A writer that never seals stages nothing.
    #[test]
    fn a_dropped_writer_stages_nothing() {
        let ledger = StagedEvidenceLedger::new(8 * MIB);
        let mut writer = EvidenceSegmentWriter::on_ledger(Arc::clone(&ledger), 8 * MIB);
        writer.write_head(b"head").unwrap();
        writer.write_plan_line(b"phase").unwrap();
        writer
            .write_metric_line(&line(b'm', 3 * MIB_BYTES))
            .unwrap();
        assert_eq!(ledger.staged(), 0);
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

    /// The capture and the reader's cancel race at one claim: whichever
    /// comes first wins, and each repeats its own answer.
    #[test]
    fn a_capture_is_kept_or_fenced_never_both() {
        let kept = RunCaptureControl::default();
        assert!(kept.keep());
        assert!(kept.keep());
        assert!(
            !kept.fence(),
            "a cancel after the capture was kept is too late"
        );
        assert!(kept.keep());

        let fenced = RunCaptureControl::default();
        assert!(fenced.fence());
        assert!(fenced.fence());
        assert!(
            !fenced.keep(),
            "a capture the reader canceled first is not kept"
        );
    }
}
