//! Admission and the capture sink: positioned writes, offset-ordered SHA-256,
//! the length expectation, the cap and the SFTP revalidation intervals
//! (ADR-0242 items 4, 5 and 7).
//!
//! A transport gets its sink only by having an observation admitted, so no
//! data byte can be accepted before the size, cap and modified time were
//! checked and the copy's quota and disk space reserved. Writes may arrive
//! out of order (SFTP replies are attributed by request id); the sink accepts
//! bytes in offset order only. A byte at the contiguous end is hashed and
//! written at once, and later out-of-order chunks wait in a bounded reorder
//! buffer until the gap before them fills. The digest therefore covers
//! exactly the bytes written, in file order, each once.
//!
//! With the copy store, the admission is staged on the runtime's blocking
//! pool before the transport connects: the volume's free bytes are measured,
//! a quota or volume with no room left refuses at once, and the unlinked copy
//! file is created. Accepted bytes then go through one bounded write queue: a
//! write job on the blocking pool, in `pwrite`s of at most `max_write_bytes`,
//! which each write waits for before returning. A write counts only once its
//! future completes with `Ok`; dropping it earlier abandons the capture. A
//! write job that outlives its sink (a stop arrived while it ran) stays paid:
//! it keeps the copy's quota lease until it exits, and the kernel retains the
//! capture's envelope meanwhile (`WriteJobs`).

use std::collections::BTreeMap;
use std::fmt;
use std::fs::File;
use std::io;
use std::os::fd::OwnedFd;
use std::sync::{Arc, Mutex, MutexGuard};

use sha2::{Digest, Sha256};
use tokio::task::JoinHandle;

use crate::workspace_browser::contract::{LiveResources, OperationId};

use super::quota::{CaptureQuota, QuotaLease};
use super::store::write_all_at;
use super::transport::StopSignal;
use super::witness::{CaptureCheck, CaptureObservation, LengthBasis};
use super::{CaptureDetail, CaptureFailure, CaptureFailureCode, SinkRefusal};
use super::{CaptureFile, CaptureStore, SealedCopy};
use super::{CaptureLimits, CaptureProtocol, CaptureRequest};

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
/// events per second (item 9, `policy::captured_copy::PROGRESS_INTERVAL`),
/// which is the consumer's (WP12f's) bound.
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

/// Where accepted bytes go: the private, unlinked copy file of the process's
/// store, or (tests only) memory.
enum Store {
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "The in-memory transport seam remains compiled; only its fixture constructor is test-only"
        )
    )]
    Memory,
    File(StagedFile),
}

/// What staging prepared on the blocking pool before the transport
/// connected: the copy file, the quota it reserves from and the volume's
/// free bytes then.
struct StagedFile {
    file: CaptureFile,
    quota: CaptureQuota,
    available: u64,
}

/// Test-only faults of the file store's write queue.
#[cfg(test)]
#[derive(Clone, Default)]
pub(super) struct WriteFaults {
    fail: Option<io::ErrorKind>,
    held: Option<Arc<HeldWrites>>,
}

/// Each write job reports on `entered`, then waits until `gate`'s sender
/// sends or drops (tests only).
#[cfg(test)]
struct HeldWrites {
    gate: Mutex<std::sync::mpsc::Receiver<()>>,
    entered: Mutex<Option<std::sync::mpsc::Sender<()>>>,
}

#[cfg(test)]
impl WriteFaults {
    pub(super) fn held(
        gate: std::sync::mpsc::Receiver<()>,
        entered: Option<std::sync::mpsc::Sender<()>>,
    ) -> Self {
        Self {
            held: Some(Arc::new(HeldWrites {
                gate: Mutex::new(gate),
                entered: Mutex::new(entered),
            })),
            ..Self::default()
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn unavailable(step: &'static str) -> CaptureFailure {
    CaptureFailure::transport(CaptureFailureCode::StorageUnavailable, step, None)
}

/// Runs synchronous file-system work on the current runtime's blocking pool
/// (AGENTS: never on an async worker); refused, never a panic, outside a
/// runtime. A dropped caller detaches the work, which still runs to its end.
async fn blocking<T: Send + 'static>(
    step: &'static str,
    work: impl FnOnce() -> Result<T, CaptureFailure> + Send + 'static,
) -> Result<T, CaptureFailure> {
    let runtime = tokio::runtime::Handle::try_current().map_err(|_| unavailable(step))?;
    runtime
        .spawn_blocking(work)
        .await
        .map_err(|_| unavailable(step))?
}

/// The copy writes still running for one capture (ADR-0242 item 8: work that
/// has not exited stays paid). A job counts from its spawn until its closure
/// ends, panics included. A sink dropped while one runs leaves its quota
/// lease here, returned when the last job ends; the kernel retains the
/// capture's scheduler envelope while `live` is not zero. A lease is returned
/// under this lock (taken before the quota's, never the other way round), so
/// `live` never reads zero while it is still out.
#[derive(Default)]
pub(crate) struct WriteJobs(Mutex<JobsState>);

#[derive(Default)]
struct JobsState {
    running: u32,
    bytes: u64,
    lease: Option<QuotaLease>,
}

impl WriteJobs {
    /// What the running jobs hold: their chunks, the writable descriptor
    /// they share and one blocking task each.
    pub(crate) fn live(&self) -> LiveResources {
        let state = lock(&self.0);
        if state.running == 0 {
            return LiveResources::default();
        }
        LiveResources {
            bytes: state.bytes,
            file_descriptors: 1,
            tasks: state.running,
            ..LiveResources::default()
        }
    }

    fn begin(self: &Arc<Self>, bytes: u64) -> JobGuard {
        let mut state = lock(&self.0);
        state.running = state.running.saturating_add(1);
        state.bytes = state.bytes.saturating_add(bytes);
        JobGuard {
            jobs: Arc::clone(self),
            bytes,
        }
    }

    /// Returns `lease` at once when no job runs, otherwise when the last one
    /// ends.
    fn keep_until_idle(&self, lease: QuotaLease) {
        let mut state = lock(&self.0);
        if state.running == 0 {
            drop(lease);
        } else {
            drop(state.lease.replace(lease));
        }
    }
}

/// One running write job's share of `WriteJobs`, released when the job's
/// closure ends.
struct JobGuard {
    jobs: Arc<WriteJobs>,
    bytes: u64,
}

impl Drop for JobGuard {
    fn drop(&mut self) {
        let mut state = lock(&self.jobs.0);
        state.running = state.running.saturating_sub(1);
        state.bytes = state.bytes.saturating_sub(self.bytes);
        if state.running == 0 {
            drop(state.lease.take());
        }
    }
}

/// The one-time admission of a capture's observation (ADR-0242 item 7),
/// derived from the capture's request so it enforces the limits the request
/// froze. It is consumed by `admit`, so a capture has at most one sink, and
/// it refuses after a stop. With the copy store it was staged before the
/// transport connected (the copy file created, the volume's free bytes
/// measured); `admit` then reserves the copy's quota and disk space, sized by
/// the admitted expectation (the full cap for a stream end), before any data
/// byte is read.
pub(crate) struct CaptureAdmission {
    capture: OperationId,
    protocol: CaptureProtocol,
    limits: CaptureLimits,
    progress: Option<Arc<dyn CaptureProgress>>,
    stop: Option<StopSignal>,
    store: Store,
    jobs: Arc<WriteJobs>,
    checked: Option<CaptureObservation>,
    #[cfg(test)]
    faults: WriteFaults,
}

impl CaptureAdmission {
    /// An admission whose sink writes an unlinked copy file of `store` and
    /// reserves its bytes in `quota` (ADR-0242 items 6 and 7), staged on the
    /// current runtime's blocking pool before the transport connects. It
    /// measures the volume's free bytes, refuses at once when the quota or
    /// the floor leaves no room for one byte (`captureQuota`,
    /// `captureDiskSpace`), and creates the copy file
    /// (`captureStorageUnavailable`). `admit` reserves the size against that
    /// measurement, so the floor is judged as of the capture's start.
    pub(crate) async fn with_store(
        request: &CaptureRequest,
        store: CaptureStore,
        quota: CaptureQuota,
        progress: Option<Arc<dyn CaptureProgress>>,
    ) -> Result<Self, CaptureFailure> {
        let staging = quota.clone();
        let (file, available) = blocking("copy.stage", move || {
            let available = store.available_bytes()?;
            staging.precheck(available)?;
            Ok((store.create_file()?, available))
        })
        .await?;
        Ok(Self::new(
            request,
            Store::File(StagedFile {
                file,
                quota,
                available,
            }),
            progress,
        ))
    }

    /// An admission whose sink keeps the copy in memory (tests only).
    #[cfg(test)]
    pub(crate) fn in_memory(
        request: &CaptureRequest,
        progress: Option<Arc<dyn CaptureProgress>>,
    ) -> Self {
        Self::new(request, Store::Memory, progress)
    }

    fn new(
        request: &CaptureRequest,
        store: Store,
        progress: Option<Arc<dyn CaptureProgress>>,
    ) -> Self {
        Self {
            capture: request.id(),
            protocol: request.protocol(),
            limits: *request.limits(),
            progress,
            stop: None,
            store,
            jobs: Arc::default(),
            checked: None,
            #[cfg(test)]
            faults: WriteFaults::default(),
        }
    }

    /// The copy writes this admission's sink will run: the kernel keeps the
    /// capture's envelope while one still runs after the transport settled.
    pub(super) fn write_jobs(&self) -> Arc<WriteJobs> {
        Arc::clone(&self.jobs)
    }

    /// Every queued write fails with `kind` instead of writing (tests only).
    #[cfg(test)]
    pub(crate) fn failing_writes(mut self, kind: io::ErrorKind) -> Self {
        self.faults.fail = Some(kind);
        self
    }

    /// Every queued write first waits until `gate`'s sender sends or drops
    /// (tests only).
    #[cfg(test)]
    pub(crate) fn held_writes(mut self, gate: std::sync::mpsc::Receiver<()>) -> Self {
        self.faults = WriteFaults::held(gate, None);
        self
    }

    /// These test faults instead (a kernel test hook; tests only).
    #[cfg(test)]
    pub(super) fn with_faults(mut self, faults: WriteFaults) -> Self {
        self.faults = faults;
        self
    }

    /// Ties the admission and its sink to the capture's stop state: after a
    /// stop, nothing is admitted and no byte is accepted (item 8).
    pub(super) fn attach_stop(&mut self, signal: StopSignal) {
        self.stop = Some(signal);
    }

    pub(crate) fn capture(&self) -> OperationId {
        self.capture
    }

    pub(crate) fn limits(&self) -> &CaptureLimits {
        &self.limits
    }

    /// The profile check without reserving anything, for a transport that
    /// must refuse before it opens the file: SFTP checks its `LSTAT`
    /// observation here, before `OPEN`. The observation is remembered, and
    /// `admit` must then receive an equal one from a fresh query (the
    /// handle's `FSTAT`), or the capture fails as a change. FTPS admits its
    /// one `MLST`-plus-`SIZE` observation directly.
    pub(crate) fn check(
        &mut self,
        observation: &CaptureObservation,
    ) -> Result<LengthExpectation, CaptureFailure> {
        if let Some(reason) = self.stop.as_ref().and_then(StopSignal::reason) {
            return Err(CaptureFailure::stopped(reason));
        }
        let expectation = observation.admissible(self.limits.max_bytes)?;
        // What the profile admits must also be what a copy's provenance can
        // state, so nothing is refused after the transfer (item 7).
        super::provenance::representable_before_transfer(self.protocol, observation)?;
        self.checked = Some(observation.clone());
        Ok(expectation)
    }

    /// Admits the observation that gives the size and returns the capture's
    /// only sink. Every refusal happens before any data byte is read: the
    /// profile check, a stop, a difference from the observation `check`
    /// remembered (`sourceChangedDuringCapture`), the process quota
    /// (`captureQuota`), the free-space floor (`captureDiskSpace`) or the copy
    /// store (`captureStorageUnavailable`).
    pub(crate) fn admit(
        mut self,
        observation: &CaptureObservation,
    ) -> Result<CaptureSink, CaptureFailure> {
        let checked = self.checked.take();
        let expectation = self.check(observation)?;
        if let Some(field) = checked
            .as_ref()
            .and_then(|checked| checked.first_difference(observation))
        {
            return Err(CaptureFailure::new(
                CaptureFailureCode::SourceChanged,
                CaptureDetail::Changed(field),
            ));
        }
        let backing = match self.store {
            Store::Memory => Backing::Memory(Vec::new()),
            Store::File(StagedFile {
                file,
                quota,
                available,
            }) => {
                let reserved = match expectation {
                    LengthExpectation::Exact(length) => length,
                    LengthExpectation::StreamEnd { .. } => self.limits.max_bytes,
                };
                // No file-system call here: the staged file and measurement.
                let lease = quota.reserve(reserved, available)?;
                Backing::File(FileBacking {
                    file: Some(file),
                    lease: Some(lease),
                    jobs: Arc::clone(&self.jobs),
                    outbox: Vec::new(),
                    outbox_offset: 0,
                    pending: None,
                    #[cfg(test)]
                    faults: self.faults,
                })
            }
        };
        let sink = CaptureSink {
            capture: self.capture,
            admitted: observation.clone(),
            compared: checked.is_some(),
            expectation,
            limits: self.limits,
            periodic: (self.protocol == CaptureProtocol::Sftp)
                .then_some(self.limits.revalidation_bytes),
            next_boundary: 1,
            revalidations: 0,
            contiguous: 0,
            pending: BTreeMap::new(),
            pending_bytes: 0,
            pending_charge: 0,
            hasher: Sha256::new(),
            backing,
            progress: self.progress,
            stop: self.stop,
            failure: None,
            writing: false,
        };
        sink.report();
        Ok(sink)
    }
}

enum Backing {
    Memory(Vec<u8>),
    File(FileBacking),
}

/// The copy file, its quota lease and its one-deep write queue.
struct FileBacking {
    /// `None` once sealed.
    file: Option<CaptureFile>,
    /// `None` once sealed; on drop, kept while a write job still runs.
    lease: Option<QuotaLease>,
    jobs: Arc<WriteJobs>,
    /// Bytes made contiguous and not yet handed to a write job.
    outbox: Vec<Vec<u8>>,
    /// The file offset of `outbox`'s first chunk.
    outbox_offset: u64,
    /// The write job in flight. It stays here when a stop ends the wait for
    /// it; it is then still running and still paid.
    pending: Option<JoinHandle<io::Result<()>>>,
    #[cfg(test)]
    faults: WriteFaults,
}

impl FileBacking {
    /// Hands the outbox to one write job on the current runtime's blocking
    /// pool; refused (never a panic) outside a runtime. The job counts in
    /// `jobs` until its closure ends.
    fn start_write(&mut self, max_write: usize) -> Result<(), CaptureFailure> {
        let runtime =
            tokio::runtime::Handle::try_current().map_err(|_| unavailable("copy.writeRuntime"))?;
        let Some(copy) = self.file.as_ref() else {
            return Err(unavailable("copy.sealed"));
        };
        let writer: Arc<File> = copy.writer();
        let chunks = std::mem::take(&mut self.outbox);
        let bytes = chunks.iter().fold(0u64, |total, chunk| {
            total.saturating_add(chunk.len() as u64)
        });
        let offset = self.outbox_offset;
        let job = self.jobs.begin(bytes);
        #[cfg(test)]
        let faults = self.faults.clone();
        self.pending = Some(runtime.spawn_blocking(move || {
            // Dropped last: the descriptor (moved into `file`) and the chunks
            // (consumed below) are released first.
            let _job = job;
            let file = writer;
            #[cfg(test)]
            {
                if let Some(held) = &faults.held {
                    if let Some(entered) = lock(&held.entered).as_ref() {
                        let _ = entered.send(());
                    }
                    let _ = lock(&held.gate).recv();
                }
                if let Some(kind) = faults.fail {
                    return Err(io::Error::from(kind));
                }
            }
            let mut offset = offset;
            for chunk in chunks {
                write_all_at(&file, offset, &chunk, max_write)?;
                offset = offset.saturating_add(chunk.len() as u64);
            }
            Ok(())
        }));
        Ok(())
    }
}

impl Drop for FileBacking {
    fn drop(&mut self) {
        // A write job still running keeps the copy's quota until it exits.
        if let Some(lease) = self.lease.take() {
            self.jobs.keep_until_idle(lease);
        }
    }
}

/// A failed write: the volume full (or a disk quota) is `captureDiskSpace`,
/// anything else `captureStorageUnavailable`.
fn write_failure(error: &io::Error) -> CaptureFailure {
    let code = match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => CaptureFailureCode::DiskSpace,
        _ => CaptureFailureCode::StorageUnavailable,
    };
    CaptureFailure::io(code, "copy.write", error.kind())
}

/// The capture's only destination for data bytes (ADR-0242 items 4, 5 and
/// 7).
///
/// Invariants:
/// - bytes in `[0, contiguous)` were each accepted once, hashed in offset
///   order and written (or are in the write queue); out-of-order chunks lie
///   in `[contiguous, window_end())` without overlapping, and their bytes
///   plus `PENDING_CHUNK_OVERHEAD_BYTES` each stay within the reorder budget;
/// - no byte lies past the exact expected length or, for a stream end, the
///   cap;
/// - SFTP: each interior boundary `k × revalidation_bytes` is matched by its
///   own revalidation while the contiguous end lies in
///   `[boundary − reorder_bytes, boundary + revalidation_bytes)`; the
///   contiguous end reaching the window's end first is a missed check;
/// - the reorder buffer and the write queue together never hold more than
///   `reorder_bytes + max_write_bytes`;
/// - the first refusal poisons the sink: every later write, revalidation
///   and the seal return it, and the transport must fail the capture;
/// - a write counts only once its future completes with `Ok`; a write future
///   dropped before then poisons the sink (`captureIncomplete`);
/// - after a stop, no byte is accepted and no write job starts.
///
/// Dropping a sink frees the copy: its descriptors close and its quota lease
/// is returned, except that a write job still running keeps the lease, its
/// chunks and the writable descriptor until it exits (`WriteJobs`).
pub(crate) struct CaptureSink {
    capture: OperationId,
    admitted: CaptureObservation,
    compared: bool,
    expectation: LengthExpectation,
    limits: CaptureLimits,
    periodic: Option<u64>,
    next_boundary: u64,
    revalidations: u64,
    contiguous: u64,
    pending: BTreeMap<u64, Vec<u8>>,
    pending_bytes: u64,
    pending_charge: u64,
    hasher: Sha256,
    backing: Backing,
    progress: Option<Arc<dyn CaptureProgress>>,
    stop: Option<StopSignal>,
    failure: Option<CaptureFailure>,
    /// A `write_at` began and has not completed: if the next call still sees
    /// it, that write's future was dropped.
    writing: bool,
}

impl fmt::Debug for CaptureSink {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CaptureSink")
            .field("expectation", &self.expectation)
            .field("contiguous", &self.contiguous)
            .field("pending_bytes", &self.pending_bytes)
            .field("revalidations", &self.revalidations)
            .field("failure", &self.failure)
            .finish_non_exhaustive()
    }
}

impl CaptureSink {
    pub(crate) fn capture(&self) -> OperationId {
        self.capture
    }

    /// The observation this sink was admitted with: the capture's
    /// pre-observation.
    pub(crate) fn admitted(&self) -> &CaptureObservation {
        &self.admitted
    }

    /// Whether the admitted observation was compared with an earlier checked
    /// one (the kernel's view of SFTP's `HandleBefore`).
    pub(crate) fn compared(&self) -> bool {
        self.compared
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
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Native capture seam inspection; retained for independent transport and ownership validation"
        )
    )]
    pub(crate) fn pending_bytes(&self) -> u64 {
        self.pending_bytes
    }

    /// The end (exclusive) below which a transport may request data now. The
    /// window only moves forward, so a data request inside it stays inside.
    /// Non-data requests (SFTP's `READ` at `size`, `FSTAT`) are not bounded
    /// by it.
    pub(crate) fn window_end(&self) -> u64 {
        self.contiguous
            .saturating_add(self.limits.reorder_bytes)
            .min(self.limit())
    }

    /// The largest single write.
    pub(crate) fn max_write_bytes(&self) -> u64 {
        self.limits.max_write_bytes
    }

    /// Revalidations seen so far.
    pub(crate) fn revalidations(&self) -> u64 {
        self.revalidations
    }

    /// The first refusal, if the sink is poisoned (a dropped write included).
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Native capture seam inspection; retained for independent transport and ownership validation"
        )
    )]
    pub(crate) fn failure(&self) -> Option<CaptureFailure> {
        self.failure.or_else(|| self.writing.then(abandoned))
    }

    /// Writes `bytes` at `offset`, in any order, each byte once. An empty
    /// write changes nothing. Refusals poison the sink:
    /// - more than `max_write_bytes` at once, or an overflowing range:
    ///   `protocol`;
    /// - past the exact length: `sourceChangedDuringCapture`; past the cap of
    ///   a stream end: `captureTooLarge`;
    /// - bytes already accepted or waiting, an out-of-order write past
    ///   `window_end`, a full reorder budget, or (SFTP) a revalidation
    ///   interval passed without its revalidation: `protocol`;
    /// - the copy file's write failing: `captureDiskSpace` for a full volume
    ///   or disk quota, `captureStorageUnavailable` otherwise;
    /// - after a stop, including one that arrives while the write waits for
    ///   its write job: the stop's code;
    /// - after an earlier write's future was dropped: `captureIncomplete`.
    ///
    /// The bytes are checked (and, when accepted in order, hashed) at the
    /// first poll. With the copy store the write then returns only once the
    /// bytes it made contiguous are written, in `pwrite`s of at most
    /// `max_write_bytes`; so the reorder buffer and the write queue never
    /// hold more than `reorder_bytes + max_write_bytes` together.
    ///
    /// Completion contract: the bytes count as accepted only when the future
    /// completes with `Ok`. Dropping it earlier abandons the capture: the
    /// sink is poisoned at once, and every later write, revalidation and the
    /// seal return `captureIncomplete` (`SinkRefusal::Abandoned`). A queued
    /// write job keeps running and stays paid until it exits. A stop ends the
    /// wait for the job promptly, so a transport never needs to drop a write:
    /// it awaits it. The sink copies only what it keeps; the caller keeps its
    /// buffer.
    pub(crate) async fn write_at(
        &mut self,
        offset: u64,
        bytes: &[u8],
    ) -> Result<(), CaptureFailure> {
        self.check_abandoned()?;
        self.writing = true;
        let written = match self.accept(offset, bytes) {
            Ok(()) => self.flush().await,
            Err(failure) => Err(failure),
        };
        self.writing = false;
        written
    }

    /// Poisons the sink when an earlier write's future was dropped.
    fn check_abandoned(&mut self) -> Result<(), CaptureFailure> {
        if !self.writing {
            return Ok(());
        }
        self.writing = false;
        self.poison(abandoned())
    }

    /// Writes `bytes` at the contiguous end (one in-order stream).
    pub(crate) async fn append(&mut self, bytes: &[u8]) -> Result<(), CaptureFailure> {
        let offset = self.contiguous;
        self.write_at(offset, bytes).await
    }

    /// Records one mid-transfer revalidation (ADR-0242 item 4: SFTP's
    /// `FSTAT` after every `revalidation_bytes`). The observation must equal
    /// the admitted one, or the capture fails as a change. The kernel counts
    /// it and matches it to the next interior boundary when the contiguous
    /// end lies in that boundary's window; an earlier one is counted only.
    /// So a transport sends boundary k's `FSTAT` after the data request that
    /// reaches the boundary (the window then holds the contiguous end at
    /// least at `boundary − reorder_bytes`), and applies its reply as it
    /// arrives, in request order.
    pub(crate) fn revalidate(
        &mut self,
        observation: &CaptureObservation,
    ) -> Result<(), CaptureFailure> {
        self.check_abandoned()?;
        if let Some(failure) = self.failure {
            return Err(failure);
        }
        if let Some(reason) = self.stop.as_ref().and_then(StopSignal::reason) {
            return self.refuse(CaptureFailure::stopped(reason));
        }
        if let Some(field) = self.admitted.first_difference(observation) {
            return self.refuse(CaptureFailure::new(
                CaptureFailureCode::SourceChanged,
                CaptureDetail::Changed(field),
            ));
        }
        self.revalidations = self.revalidations.saturating_add(1);
        if let Some(boundary) = self.pending_boundary() {
            if self.contiguous >= self.boundary_deadline(boundary) {
                return self.refuse(missed_revalidation());
            }
            if self.contiguous >= boundary.saturating_sub(self.limits.reorder_bytes) {
                self.next_boundary = self.next_boundary.saturating_add(1);
            }
        }
        Ok(())
    }

    /// The next interior boundary still waiting for its revalidation.
    fn pending_boundary(&self) -> Option<u64> {
        let interval = self.periodic?;
        let boundary = self.next_boundary.saturating_mul(interval);
        (boundary < self.limit()).then_some(boundary)
    }

    /// The contiguous end at which `boundary`'s revalidation is missed.
    fn boundary_deadline(&self, boundary: u64) -> u64 {
        boundary.saturating_add(self.periodic.unwrap_or(u64::MAX))
    }

    /// Waits for the write job in flight, then writes whatever is queued. A
    /// stop ends the wait at once and poisons the sink; the job's handle stays
    /// here, still running and paid. No job starts after a stop.
    async fn flush(&mut self) -> Result<(), CaptureFailure> {
        let max_write = usize::try_from(self.limits.max_write_bytes).unwrap_or(usize::MAX);
        let stop = self.stop.clone();
        loop {
            let Backing::File(file) = &mut self.backing else {
                return Ok(());
            };
            let joined = if let Some(pending) = file.pending.as_mut() {
                let waited = match &stop {
                    Some(stop) => tokio::select! {
                        biased;
                        joined = pending => Ok(joined),
                        reason = stop.stopped() => Err(reason),
                    },
                    None => Ok(pending.await),
                };
                match waited {
                    Ok(joined) => {
                        file.pending = None;
                        joined
                    }
                    Err(reason) => return self.poison(CaptureFailure::stopped(reason)),
                }
            } else if !file.outbox.is_empty() {
                if let Some(reason) = stop.as_ref().and_then(StopSignal::reason) {
                    return self.poison(CaptureFailure::stopped(reason));
                }
                match file.start_write(max_write) {
                    Ok(()) => continue,
                    Err(failure) => return self.refuse(failure),
                }
            } else {
                return Ok(());
            };
            let failure = match joined {
                Ok(Ok(())) => continue,
                Ok(Err(error)) => write_failure(&error),
                Err(_) => CaptureFailure::transport(
                    CaptureFailureCode::StorageUnavailable,
                    "copy.writeJob",
                    None,
                ),
            };
            if self.failure.is_none() {
                return self.refuse(failure);
            }
            return Err(self.failure.unwrap_or(failure));
        }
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
            self.commit(bytes.to_vec());
            self.drain();
            self.report();
            if self
                .pending_boundary()
                .is_some_and(|boundary| self.contiguous >= self.boundary_deadline(boundary))
            {
                return self.refuse(missed_revalidation());
            }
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

    /// Hashes `chunk` at the contiguous end and hands it to the backing.
    fn commit(&mut self, chunk: Vec<u8>) {
        self.hasher.update(&chunk);
        let length = chunk.len() as u64;
        match &mut self.backing {
            Backing::Memory(content) => content.extend_from_slice(&chunk),
            Backing::File(file) => {
                if file.outbox.is_empty() {
                    file.outbox_offset = self.contiguous;
                }
                file.outbox.push(chunk);
            }
        }
        self.contiguous += length;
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
            self.commit(chunk);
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

    /// Poisons the sink with `failure` unless it already is; returns the
    /// first refusal.
    fn poison(&mut self, failure: CaptureFailure) -> Result<(), CaptureFailure> {
        Err(*self.failure.get_or_insert(failure))
    }

    /// Completes the copy: refused when poisoned (a dropped write included),
    /// stopped, missing bytes (an exact length not reached, or chunks still
    /// waiting behind a gap), or (SFTP) missing a revalidation for an interior
    /// boundary. With the copy store it waits for the last write, then on the
    /// blocking pool closes the only writable descriptor and checks the
    /// copy's length, and shrinks the quota lease to it. A refusal drops the
    /// sink, which frees the copy.
    pub(super) async fn seal(mut self) -> Result<CapturedContent, CaptureFailure> {
        self.check_abandoned()?;
        // A poisoned sink refuses at once; a job it left running stays paid.
        if let Some(failure) = self.failure {
            return Err(failure);
        }
        self.flush().await?;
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
        if self.pending_boundary().is_some() {
            return Err(missed_revalidation());
        }
        let length = self.contiguous;
        let backing = match &mut self.backing {
            Backing::Memory(content) => ContentBacking::Memory(std::mem::take(content)),
            Backing::File(file) => {
                let (Some(copy), Some(mut lease)) = (file.file.take(), file.lease.take()) else {
                    return Err(unavailable("copy.sealed"));
                };
                // No write job runs (flushed above), so a refusal may return
                // the lease at once.
                let copy = blocking("copy.seal", move || copy.seal(length)).await?;
                lease.seal(length);
                ContentBacking::File { copy, lease }
            }
        };
        Ok(CapturedContent {
            length,
            sha256: self.hasher.finalize().into(),
            basis: match self.expectation {
                LengthExpectation::Exact(_) => LengthBasis::Exact,
                LengthExpectation::StreamEnd { .. } => LengthBasis::StreamEnd,
            },
            backing,
        })
    }
}

fn refusal(code: CaptureFailureCode, reason: SinkRefusal) -> CaptureFailure {
    CaptureFailure::new(code, CaptureDetail::Sink(reason))
}

fn abandoned() -> CaptureFailure {
    refusal(CaptureFailureCode::Incomplete, SinkRefusal::Abandoned)
}

fn missed_revalidation() -> CaptureFailure {
    CaptureFailure::new(
        CaptureFailureCode::Protocol,
        CaptureDetail::MissingCheck(CaptureCheck::PeriodicHandle),
    )
}

enum ContentBacking {
    Memory(Vec<u8>),
    File { copy: SealedCopy, lease: QuotaLease },
}

/// The sealed copy (ADR-0242 items 5 and 6): its length, SHA-256 and length
/// basis, and the bytes: the read-only descriptor of the unlinked copy file
/// with its quota lease (or, in tests, memory). Formed only by sealing a
/// complete sink; dropping it closes the descriptor and returns the quota.
pub(crate) struct CapturedContent {
    length: u64,
    sha256: [u8; 32],
    basis: LengthBasis,
    backing: ContentBacking,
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

    /// The read-only descriptor and the quota lease, for delivery (WP12f):
    /// the descriptor goes to the Worker as a Submit-owned right (ADR-0216);
    /// the lease stays with the Session and is dropped only on the Worker's
    /// source-release acknowledgement or at its epoch's end (item 6). `None`
    /// for an in-memory copy, which only tests make.
    pub(crate) fn into_delivery(self) -> Option<(OwnedFd, QuotaLease)> {
        match self.backing {
            ContentBacking::File { copy, lease } => {
                debug_assert_eq!(self.length, copy.length());
                Some((copy.into_descriptor(), lease))
            }
            ContentBacking::Memory(bytes) => {
                drop(bytes);
                None
            }
        }
    }

    /// Every byte of the copy (tests only).
    #[cfg(test)]
    pub(crate) fn bytes(&self) -> Vec<u8> {
        match &self.backing {
            ContentBacking::Memory(content) => content.clone(),
            ContentBacking::File { copy, .. } => copy.read_all().unwrap_or_default(),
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
