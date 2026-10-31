//! Admission and the capture sink: positioned writes, offset-ordered SHA-256,
//! the length expectation and the cap (ADR-0242 items 4, 5 and 7).
//!
//! A transport gets its sink only by having an observation admitted, so no
//! data byte can be accepted before the size, cap and modified time were
//! checked and the copy's space reserved. Writes may arrive out of order
//! (SFTP replies are attributed by request id); the sink accepts bytes in
//! offset order only. A byte at the contiguous end is hashed and written at
//! once, and later out-of-order chunks wait in a bounded reorder buffer until
//! the gap before them fills. The digest therefore covers exactly the bytes
//! written, in file order, each once.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use sha2::{Digest, Sha256};

use super::failure::{CaptureDetail, CaptureFailure, CaptureFailureCode, SinkRefusal};
use super::transport::StopSignal;
use super::witness::{CaptureObservation, LengthBasis};

/// The charge for one out-of-order chunk beyond its bytes: its allocation
/// and its reorder-map entry. With it, many tiny chunks cannot hold more
/// memory than the reorder budget. A D8 proposal, adopted under the owner's
/// 2026-10-31 delegation (ADR-0242); WP-P measurement may revise it.
pub(crate) const PENDING_CHUNK_OVERHEAD_BYTES: u64 = 128;

/// One progress report of the copy stage (ADR-0242 item 9: `copyingSource`
/// with exact byte counts).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CaptureProgressReport {
    /// Bytes accepted in offset order: received, hashed and written.
    pub copied: u64,
    /// The exact length when one is known; `None` for a stream end.
    pub total: Option<u64>,
}

/// Receives progress on the capture task: once at admission (`copied` 0) and
/// whenever the contiguous byte count advances. An implementation must not
/// block or await, and coalesces: the Job publishes at most four progress
/// events per second (item 9).
pub(crate) trait CaptureProgress: Send + Sync {
    fn report(&self, report: CaptureProgressReport);
}

/// What the sink expects to receive (ADR-0242 items 4 and 7), fixed at
/// admission.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum LengthExpectation {
    /// Exactly this many bytes (SFTP size, FTP `SIZE`). A byte past it is a
    /// change of the source.
    Exact(u64),
    /// FTPS without `SIZE`: up to the cap, ending at the authenticated stream
    /// end. `advertised` is the approximate MLST size fact.
    StreamEnd { advertised: Option<u64> },
}

#[derive(Clone, Copy, Debug)]
struct SinkLimits {
    max_bytes: u64,
    max_write_bytes: u64,
    reorder_bytes: u64,
}

/// Where accepted bytes go. WP12a0 has only the in-memory store, which only
/// tests construct; the owner-only, unlinked copy file arrives with the copy
/// store in the rest of WP12a.
enum Store {
    Memory,
}

enum Backing {
    Memory(Vec<u8>),
}

/// The one-time admission of a capture's observation (ADR-0242 item 7). It
/// is consumed by `admit`, so a capture has at most one sink, and it refuses
/// after a stop. The rest of WP12a reserves the process quota and the copy's
/// disk space here, sized by the admitted expectation (the full cap for a
/// stream end), before any data byte is read.
pub(crate) struct CaptureAdmission {
    limits: SinkLimits,
    progress: Option<Arc<dyn CaptureProgress>>,
    stop: Option<StopSignal>,
    store: Store,
}

impl CaptureAdmission {
    /// An admission whose sink keeps the copy in memory (tests only).
    #[cfg(test)]
    pub(crate) fn in_memory(
        limits: &super::CaptureLimits,
        progress: Option<Arc<dyn CaptureProgress>>,
    ) -> Self {
        Self {
            limits: SinkLimits {
                max_bytes: limits.max_bytes,
                max_write_bytes: limits.max_write_bytes,
                reorder_bytes: limits.reorder_bytes,
            },
            progress,
            stop: None,
            store: Store::Memory,
        }
    }

    /// Ties the admission and its sink to the capture's stop state: after a
    /// stop, nothing is admitted and no byte is accepted (item 8).
    pub(super) fn attach_stop(&mut self, signal: StopSignal) {
        self.stop = Some(signal);
    }

    /// The per-copy cap this admission checks against.
    pub(crate) fn max_bytes(&self) -> u64 {
        self.limits.max_bytes
    }

    /// The pure profile check without reserving anything, for a transport
    /// that must refuse before it opens the file (SFTP after `LSTAT`, before
    /// `OPEN`).
    pub(crate) fn check(
        &self,
        observation: &CaptureObservation,
    ) -> Result<LengthExpectation, CaptureFailure> {
        if let Some(reason) = self.stop.as_ref().and_then(StopSignal::reason) {
            return Err(CaptureFailure::stopped(reason));
        }
        observation.admissible(self.limits.max_bytes)
    }

    /// Admits the observation that gives the size and returns the capture's
    /// only sink. Every refusal happens before any data byte is read.
    pub(crate) fn admit(
        self,
        observation: &CaptureObservation,
    ) -> Result<CaptureSink, CaptureFailure> {
        let expectation = self.check(observation)?;
        let backing = match self.store {
            Store::Memory => Backing::Memory(Vec::new()),
        };
        let sink = CaptureSink {
            admitted: observation.clone(),
            expectation,
            limits: self.limits,
            contiguous: 0,
            pending: BTreeMap::new(),
            pending_bytes: 0,
            pending_charge: 0,
            hasher: Sha256::new(),
            backing,
            progress: self.progress,
            stop: self.stop,
            failure: None,
        };
        sink.report();
        Ok(sink)
    }
}

/// The capture's only destination for data bytes (ADR-0242 items 4, 5 and
/// 7).
///
/// Invariants:
/// - bytes in `[0, contiguous)` were each accepted once, hashed in offset
///   order and written; out-of-order chunks lie in
///   `[contiguous, window_end())` without overlapping, and their bytes plus
///   `PENDING_CHUNK_OVERHEAD_BYTES` each stay within the reorder budget;
/// - no byte lies past the exact expected length or, for a stream end, the
///   cap;
/// - the first refusal poisons the sink: every later write and the seal
///   return it, and the transport must fail the capture;
/// - after a stop, no byte is accepted.
///
/// Dropping a sink frees the copy (and, with the copy store, its
/// reservation).
pub(crate) struct CaptureSink {
    admitted: CaptureObservation,
    expectation: LengthExpectation,
    limits: SinkLimits,
    contiguous: u64,
    pending: BTreeMap<u64, Vec<u8>>,
    pending_bytes: u64,
    pending_charge: u64,
    hasher: Sha256,
    backing: Backing,
    progress: Option<Arc<dyn CaptureProgress>>,
    stop: Option<StopSignal>,
    failure: Option<CaptureFailure>,
}

impl fmt::Debug for CaptureSink {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CaptureSink")
            .field("expectation", &self.expectation)
            .field("contiguous", &self.contiguous)
            .field("pending_bytes", &self.pending_bytes)
            .field("failure", &self.failure)
            .finish_non_exhaustive()
    }
}

impl CaptureSink {
    /// The observation this sink was admitted with: the capture's
    /// pre-observation.
    pub(crate) fn admitted(&self) -> &CaptureObservation {
        &self.admitted
    }

    pub(crate) fn expectation(&self) -> LengthExpectation {
        self.expectation
    }

    /// The most bytes this sink accepts: the exact length, or the cap.
    pub(crate) fn limit(&self) -> u64 {
        match self.expectation {
            LengthExpectation::Exact(length) => length,
            LengthExpectation::StreamEnd { .. } => self.limits.max_bytes,
        }
    }

    /// Bytes accepted in offset order from offset 0.
    pub(crate) fn contiguous(&self) -> u64 {
        self.contiguous
    }

    /// Data bytes waiting out of order.
    pub(crate) fn pending_bytes(&self) -> u64 {
        self.pending_bytes
    }

    /// The end (exclusive) below which a transport may request data now. The
    /// window only moves forward, so a read requested inside it stays inside.
    pub(crate) fn window_end(&self) -> u64 {
        self.contiguous
            .saturating_add(self.limits.reorder_bytes)
            .min(self.limit())
    }

    /// The largest single write.
    pub(crate) fn max_write_bytes(&self) -> u64 {
        self.limits.max_write_bytes
    }

    /// The first refusal, if the sink is poisoned.
    pub(crate) fn failure(&self) -> Option<CaptureFailure> {
        self.failure
    }

    /// Writes `bytes` at `offset`, in any order, each byte once. An empty
    /// write changes nothing. Refusals poison the sink:
    /// - more than `max_write_bytes` at once, or an overflowing range:
    ///   `protocol`;
    /// - past the exact length: `sourceChangedDuringCapture`; past the cap of
    ///   a stream end: `captureTooLarge`;
    /// - bytes already accepted or waiting, an out-of-order write past
    ///   `window_end`, or a full reorder budget: `protocol`;
    /// - after a stop: the stop's code.
    ///
    /// The bytes are accepted or refused before the future first waits, so
    /// dropping the future never leaves a write half done. (The copy store's
    /// write queue may then wait for room.)
    pub(crate) async fn write_at(
        &mut self,
        offset: u64,
        bytes: &[u8],
    ) -> Result<(), CaptureFailure> {
        self.accept(offset, bytes)
    }

    /// Writes `bytes` at the contiguous end (one in-order stream).
    pub(crate) async fn append(&mut self, bytes: &[u8]) -> Result<(), CaptureFailure> {
        self.accept(self.contiguous, bytes)
    }

    fn accept(&mut self, offset: u64, bytes: &[u8]) -> Result<(), CaptureFailure> {
        if let Some(failure) = self.failure {
            return Err(failure);
        }
        if let Some(reason) = self.stop.as_ref().and_then(StopSignal::reason) {
            return self.refuse(CaptureFailure::stopped(reason));
        }
        if bytes.is_empty() {
            return Ok(());
        }
        let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if length > self.limits.max_write_bytes {
            return self.refuse(refusal(
                CaptureFailureCode::Protocol,
                SinkRefusal::ChunkTooLarge,
            ));
        }
        let Some(end) = offset.checked_add(length) else {
            return self.refuse(refusal(CaptureFailureCode::Protocol, SinkRefusal::Overflow));
        };
        match self.expectation {
            LengthExpectation::Exact(expected) if end > expected => {
                return self.refuse(refusal(
                    CaptureFailureCode::SourceChanged,
                    SinkRefusal::BeyondExpectedLength,
                ));
            }
            LengthExpectation::StreamEnd { .. } if end > self.limits.max_bytes => {
                return self.refuse(refusal(
                    CaptureFailureCode::TooLarge,
                    SinkRefusal::BeyondCap,
                ));
            }
            _ => {}
        }
        if offset < self.contiguous || self.overlaps_pending(offset, end) {
            return self.refuse(refusal(CaptureFailureCode::Protocol, SinkRefusal::Overlap));
        }
        if offset == self.contiguous {
            self.commit(bytes);
            self.drain();
            self.report();
            return Ok(());
        }
        if end > self.contiguous.saturating_add(self.limits.reorder_bytes) {
            return self.refuse(refusal(
                CaptureFailureCode::Protocol,
                SinkRefusal::OutsideWindow,
            ));
        }
        let charge = length.saturating_add(PENDING_CHUNK_OVERHEAD_BYTES);
        if self.pending_charge.saturating_add(charge) > self.limits.reorder_bytes {
            return self.refuse(refusal(
                CaptureFailureCode::Protocol,
                SinkRefusal::ReorderFull,
            ));
        }
        self.pending.insert(offset, bytes.to_vec());
        self.pending_bytes += length;
        self.pending_charge += charge;
        Ok(())
    }

    fn overlaps_pending(&self, offset: u64, end: u64) -> bool {
        let earlier = self
            .pending
            .range(..=offset)
            .next_back()
            .is_some_and(|(start, chunk)| start.saturating_add(chunk.len() as u64) > offset);
        let later = self
            .pending
            .range(offset..)
            .next()
            .is_some_and(|(start, _)| *start < end);
        earlier || later
    }

    fn commit(&mut self, bytes: &[u8]) {
        self.hasher.update(bytes);
        match &mut self.backing {
            Backing::Memory(content) => content.extend_from_slice(bytes),
        }
        self.contiguous += bytes.len() as u64;
    }

    fn drain(&mut self) {
        while let Some(entry) = self.pending.first_entry() {
            if *entry.key() != self.contiguous {
                break;
            }
            let chunk = entry.remove();
            let length = chunk.len() as u64;
            self.pending_bytes -= length;
            self.pending_charge -= length + PENDING_CHUNK_OVERHEAD_BYTES;
            self.commit(&chunk);
        }
    }

    fn report(&self) {
        if let Some(progress) = &self.progress {
            progress.report(CaptureProgressReport {
                copied: self.contiguous,
                total: match self.expectation {
                    LengthExpectation::Exact(length) => Some(length),
                    LengthExpectation::StreamEnd { .. } => None,
                },
            });
        }
    }

    fn refuse(&mut self, failure: CaptureFailure) -> Result<(), CaptureFailure> {
        self.failure = Some(failure);
        Err(failure)
    }

    /// Completes the copy: refused when poisoned, stopped, or missing bytes
    /// (an exact length not reached, or chunks still waiting behind a gap).
    /// A refusal drops the sink, which frees the copy.
    pub(super) async fn seal(self) -> Result<CapturedContent, CaptureFailure> {
        if let Some(failure) = self.failure {
            return Err(failure);
        }
        if let Some(reason) = self.stop.as_ref().and_then(StopSignal::reason) {
            return Err(CaptureFailure::stopped(reason));
        }
        let complete = self.pending.is_empty()
            && match self.expectation {
                LengthExpectation::Exact(length) => self.contiguous == length,
                LengthExpectation::StreamEnd { .. } => true,
            };
        if !complete {
            return Err(refusal(
                CaptureFailureCode::Incomplete,
                SinkRefusal::Incomplete,
            ));
        }
        Ok(CapturedContent {
            length: self.contiguous,
            sha256: self.hasher.finalize().into(),
            basis: match self.expectation {
                LengthExpectation::Exact(_) => LengthBasis::Exact,
                LengthExpectation::StreamEnd { .. } => LengthBasis::StreamEnd,
            },
            backing: self.backing,
        })
    }
}

fn refusal(code: CaptureFailureCode, reason: SinkRefusal) -> CaptureFailure {
    CaptureFailure::new(code, CaptureDetail::Sink(reason))
}

/// The sealed copy (ADR-0242 items 5 and 6): its length, SHA-256 and length
/// basis, and the bytes (in memory in WP12a0; the read-only descriptor of the
/// unlinked copy file with the copy store). Formed only by sealing a complete
/// sink; dropping it frees the copy.
pub(crate) struct CapturedContent {
    length: u64,
    sha256: [u8; 32],
    basis: LengthBasis,
    backing: Backing,
}

impl CapturedContent {
    pub(crate) fn length(&self) -> u64 {
        self.length
    }

    pub(crate) fn sha256(&self) -> [u8; 32] {
        self.sha256
    }

    pub(crate) fn basis(&self) -> LengthBasis {
        self.basis
    }

    /// The copied bytes of an in-memory copy (tests only).
    #[cfg(test)]
    pub(crate) fn bytes(&self) -> &[u8] {
        match &self.backing {
            Backing::Memory(content) => content,
        }
    }
}

impl fmt::Debug for CapturedContent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never the copy's location or descriptor.
        formatter
            .debug_struct("CapturedContent")
            .field("length", &self.length)
            .field("sha256", &hex::encode(self.sha256))
            .field("basis", &self.basis)
            .finish_non_exhaustive()
    }
}
