//! An in-memory capture transport and a harness, for tests (WP12a0).
//!
//! `FakeTransport` serves one scripted remote file the way ADR-0242 item 4
//! specifies the two protocols: an SFTP-shaped capture pipelines `READ`s,
//! attributes replies by request, may receive them out of order or short,
//! requires EOF at `size` and compares its final observation; an FTPS-shaped
//! capture reads one in-order stream over exactly one data connection. Both
//! debit their attempt first, admit their pre-observation before reading any
//! data byte, write only through the sink inside its window, and settle under
//! cleanup tickets. Scripts inject the failures ADR-0242 names.
//!
//! `Harness` runs any `CaptureTransport` through the kernel's `capture` with
//! an in-memory admission, so WP12b and WP12c can drive their transports
//! against scripted servers, and WP12f its orchestration against the fake.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::Notify;

use crate::workspace_browser::contract::{
    BindingRevision, BrowserClock, CleanupAction, CleanupLimits, LiveResources,
    MonotonicBrowserClock, OperationId, RetainedOwnership, StopHandle, StopReason, Tick, WorkCost,
};
use crate::workspace_browser::wire::{BrowserModifiedTime, BrowserTimePrecision};

use super::{
    CaptureAdmission, CaptureAuthority, CaptureCheck, CaptureChecks, CaptureControl,
    CaptureCounters, CaptureEnd, CaptureFailure, CaptureFailureCode, CaptureLimits,
    CaptureObservation, CaptureOperation, CaptureOutcome, CaptureProgress, CaptureProgressReport,
    CaptureProtocol, CaptureRequest, CaptureResources, CaptureSettlement, CaptureSink,
    CaptureTarget, CaptureTransferred, CaptureTransport, ConnectionAttempts, LengthExpectation,
    ListedFacts, ObservedKind, ObservedSize, ObservedUnique, SizeBasis, capture,
};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Small coherent limits: 1 MiB per copy, 64 KiB writes, a 256 KiB reorder
/// budget, a 30 s wall.
pub(crate) fn test_limits() -> CaptureLimits {
    CaptureLimits {
        max_bytes: 1024 * 1024,
        wall: Duration::from_secs(30),
        max_write_bytes: 64 * 1024,
        reorder_bytes: 256 * 1024,
        memory_bytes: 1024 * 1024,
        cleanup: CleanupLimits {
            calls: 8,
            bytes: 64 * 1024,
            tasks: 4,
            grace: Duration::from_secs(5),
        },
    }
}

/// A confirmed (trust epoch 1) Binding of `protocol`'s test endpoint.
pub(crate) fn test_binding(protocol: CaptureProtocol) -> BindingRevision {
    BindingRevision {
        connection: "connection-1".to_owned(),
        revision: "revision-1".to_owned(),
        binding: "binding-1".to_owned(),
        endpoint: format!("{}files.example:2222", protocol.scheme()),
        trust_epoch: 1,
    }
}

/// A request for `/data/<relative>` under the Mount `/data`.
pub(crate) fn test_request(
    protocol: CaptureProtocol,
    relative: &[u8],
    limits: CaptureLimits,
    listed: Option<ListedFacts>,
) -> CaptureRequest {
    CaptureRequest::new(
        OperationId(7),
        protocol,
        test_binding(protocol),
        "mount-1".to_owned(),
        CaptureTarget::new(b"/data", relative).expect("valid target"),
        listed,
        limits,
    )
    .expect("valid request")
}

pub(crate) fn test_clock() -> Arc<dyn BrowserClock> {
    Arc::new(MonotonicBrowserClock::new())
}

/// A connection-attempt budget that counts what it admitted.
pub(crate) struct CountedAttempts {
    budget: u32,
    used: AtomicU32,
}

impl CountedAttempts {
    pub(crate) fn new(budget: u32) -> Arc<Self> {
        Arc::new(Self {
            budget,
            used: AtomicU32::new(0),
        })
    }

    pub(crate) fn used(&self) -> u32 {
        self.used.load(Ordering::SeqCst)
    }
}

impl ConnectionAttempts for CountedAttempts {
    fn admit(&self, _now: Tick) -> Result<(), CaptureFailure> {
        self.used
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |used| {
                (used < self.budget).then_some(used + 1)
            })
            .map(|_| ())
            .map_err(|_| {
                CaptureFailure::transport(
                    CaptureFailureCode::ConnectionAttemptLimit,
                    "test.attempts",
                    None,
                )
            })
    }
}

type ProgressHook = Box<dyn Fn(CaptureProgressReport) + Send + Sync>;

/// Records every progress report; an optional hook runs on each one.
#[derive(Default)]
pub(crate) struct RecordedProgress {
    reports: Mutex<Vec<CaptureProgressReport>>,
    hook: Mutex<Option<ProgressHook>>,
}

impl RecordedProgress {
    pub(crate) fn reports(&self) -> Vec<CaptureProgressReport> {
        lock(&self.reports).clone()
    }

    pub(crate) fn on_report(&self, hook: impl Fn(CaptureProgressReport) + Send + Sync + 'static) {
        *lock(&self.hook) = Some(Box::new(hook));
    }
}

impl CaptureProgress for RecordedProgress {
    fn report(&self, report: CaptureProgressReport) {
        lock(&self.reports).push(report);
        if let Some(hook) = lock(&self.hook).as_ref() {
            hook(report);
        }
    }
}

/// Everything one capture run needs, built from a request: the control, the
/// authority over a counted attempt budget, and recorded progress.
pub(crate) struct Harness<S> {
    pub request: CaptureRequest,
    pub control: CaptureControl<S>,
    pub authority: Arc<CaptureAuthority>,
    pub attempts: Arc<CountedAttempts>,
    pub progress: Arc<RecordedProgress>,
}

impl<S: StopHandle> Harness<S> {
    /// Four attempts per interval, as ADR-0240 item 10 allows.
    pub(crate) fn new<T: CaptureTransport<Stop = S>>(
        transport: &T,
        request: CaptureRequest,
    ) -> Self {
        Self::with_attempts(transport, request, CountedAttempts::new(4))
    }

    pub(crate) fn with_attempts<T: CaptureTransport<Stop = S>>(
        transport: &T,
        request: CaptureRequest,
        attempts: Arc<CountedAttempts>,
    ) -> Self {
        let authority = CaptureAuthority::new(
            request.id(),
            request.limits(),
            test_clock(),
            Arc::clone(&attempts) as Arc<dyn ConnectionAttempts>,
        )
        .expect("valid authority");
        Self {
            control: CaptureControl::new(transport.new_stop_handle(request.id())),
            request,
            authority,
            attempts,
            progress: Arc::new(RecordedProgress::default()),
        }
    }

    /// Runs the capture through the kernel with an in-memory admission.
    pub(crate) async fn run<T: CaptureTransport<Stop = S>>(&self, transport: &T) -> CaptureOutcome {
        let admission = CaptureAdmission::in_memory(
            self.request.limits(),
            Some(Arc::clone(&self.progress) as Arc<dyn CaptureProgress>),
        );
        capture(
            transport,
            self.request.clone(),
            self.control.clone(),
            Arc::clone(&self.authority),
            admission,
        )
        .await
    }
}

/// A stop handle without a reason: like the SFTP Driver's, it implements only
/// `request_stop`, so the kernel's own record decides the reason.
#[derive(Clone, Default)]
pub(crate) struct FakeStop(Arc<FakeStopState>);

#[derive(Default)]
struct FakeStopState {
    stopped: AtomicBool,
    notify: Notify,
}

impl FakeStop {
    pub(crate) fn is_stopped(&self) -> bool {
        self.0.stopped.load(Ordering::SeqCst)
    }

    async fn stopped(&self) {
        loop {
            let notified = self.0.notify.notified();
            let mut notified = std::pin::pin!(notified);
            notified.as_mut().enable();
            if self.is_stopped() {
                return;
            }
            notified.await;
        }
    }
}

impl StopHandle for FakeStop {
    fn request_stop(&self, _reason: StopReason) {
        self.0.stopped.store(true, Ordering::SeqCst);
        self.0.notify.notify_waiters();
    }
}

/// How the fake server reports the size.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FakeSize {
    /// SFTP attributes or FTP `SIZE`.
    Exact,
    /// An MLST `size` fact without `SIZE`.
    Approximate,
    Missing,
}

/// The remote file as the fake server holds it.
#[derive(Clone, Debug)]
pub(crate) struct FakeRemote {
    pub kind: ObservedKind,
    pub content: Vec<u8>,
    pub modified: Option<BrowserModifiedTime>,
    pub size: FakeSize,
    pub unique: Option<Vec<u8>>,
}

impl FakeRemote {
    /// A regular file with an exact size and a seconds-precision mtime.
    pub(crate) fn file(content: &[u8]) -> Self {
        Self {
            kind: ObservedKind::RegularFile,
            content: content.to_vec(),
            modified: Some(BrowserModifiedTime {
                unix_seconds: 1_793_000_000,
                nanoseconds: 0,
                precision: BrowserTimePrecision::Seconds,
            }),
            size: FakeSize::Exact,
            unique: None,
        }
    }

    fn observe(&self) -> CaptureObservation {
        let bytes = self.content.len() as u64;
        CaptureObservation {
            kind: self.kind,
            size: match self.size {
                FakeSize::Exact => Some(ObservedSize {
                    bytes,
                    basis: SizeBasis::Exact,
                }),
                FakeSize::Approximate => Some(ObservedSize {
                    bytes,
                    basis: SizeBasis::Approximate,
                }),
                FakeSize::Missing => None,
            },
            modified: self.modified.clone(),
            unique: self.unique.as_deref().and_then(ObservedUnique::new),
        }
    }

    /// At most `length` bytes at `offset`; empty at or past the end (EOF).
    fn read(&self, offset: u64, length: u64) -> Vec<u8> {
        let start = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(self.content.len());
        let end = start
            .saturating_add(usize::try_from(length).unwrap_or(usize::MAX))
            .min(self.content.len());
        self.content[start..end].to_vec()
    }

    fn bump_modified(&mut self) {
        if let Some(modified) = &mut self.modified {
            modified.unix_seconds += 1;
        }
    }
}

/// A server-side change during the transfer.
#[derive(Clone, Debug)]
pub(crate) enum FakeChange {
    /// Append bytes; the mtime moves.
    Append(Vec<u8>),
    /// Truncate to a length; the mtime moves.
    Truncate(u64),
    /// Overwrite in place. With `restore_modified` the mtime stays (a
    /// same-size `touch -r` rewrite, which no observation detects: B-R4).
    Rewrite {
        at: u64,
        bytes: Vec<u8>,
        restore_modified: bool,
    },
}

/// What the fake does, beside serving the file.
#[derive(Clone, Debug)]
pub(crate) struct FakeScript {
    /// Bytes per request (SFTP `READ` length; FTPS read size).
    pub chunk: u64,
    /// Requests in flight (SFTP).
    pub window: usize,
    /// Deliver each batch of replies in reverse order (SFTP).
    pub reverse: bool,
    /// `(request offset, bytes returned)`: one short reply to the first
    /// request at that offset (SFTP).
    pub short_reads: Vec<(u64, u64)>,
    /// Change the file once the contiguous bytes reach this offset.
    pub change: Option<(u64, FakeChange)>,
    /// Stop delivering once the contiguous bytes reach this offset, until a
    /// stop arrives.
    pub stall_after: Option<u64>,
    /// Never notice a stop request (to prove the kernel refuses a late
    /// completion).
    pub ignore_stop: bool,
    pub prepare_failure: Option<CaptureFailure>,
    /// Fail at the connection, after the attempt.
    pub connect_failure: Option<CaptureFailure>,
    /// Connect without debiting the attempt (a broken transport).
    pub skip_attempt: bool,
    /// Claim every required check but this one (a broken transport).
    pub omit_check: Option<CaptureCheck>,
    /// Leave one task unexited at `finish`.
    pub quarantine: bool,
}

impl Default for FakeScript {
    fn default() -> Self {
        Self {
            chunk: 4,
            window: 4,
            reverse: false,
            short_reads: Vec::new(),
            change: None,
            stall_after: None,
            ignore_stop: false,
            prepare_failure: None,
            connect_failure: None,
            skip_attempt: false,
            omit_check: None,
            quarantine: false,
        }
    }
}

/// What the fake did, in order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum FakeEvent {
    Prepared,
    Attempted,
    Connected,
    Observed,
    Admitted(LengthExpectation),
    Requested { offset: u64, length: u64 },
    Stalled,
    Finished { completed: bool },
}

/// The fake capture transport.
pub(crate) struct FakeTransport {
    protocol: CaptureProtocol,
    remote: Arc<Mutex<FakeRemote>>,
    script: FakeScript,
    events: Arc<Mutex<Vec<FakeEvent>>>,
    unexited: Arc<AtomicU32>,
}

impl FakeTransport {
    pub(crate) fn new(protocol: CaptureProtocol, remote: FakeRemote, script: FakeScript) -> Self {
        Self {
            protocol,
            remote: Arc::new(Mutex::new(remote)),
            script,
            events: Arc::default(),
            unexited: Arc::default(),
        }
    }

    pub(crate) fn events(&self) -> Vec<FakeEvent> {
        lock(&self.events).clone()
    }

    pub(crate) fn remote(&self) -> FakeRemote {
        lock(&self.remote).clone()
    }

    /// Lets a quarantined task exit.
    pub(crate) fn release_quarantined(&self) {
        self.unexited.store(0, Ordering::SeqCst);
    }
}

impl CaptureTransport for FakeTransport {
    type Stop = FakeStop;
    type Capture = FakeCapture;

    fn protocol(&self) -> CaptureProtocol {
        self.protocol
    }

    fn new_stop_handle(&self, _capture: OperationId) -> FakeStop {
        FakeStop::default()
    }

    async fn prepare(
        &self,
        request: CaptureRequest,
        stop: FakeStop,
        authority: Arc<CaptureAuthority>,
    ) -> Result<FakeCapture, CaptureFailure> {
        if stop.is_stopped() {
            return Err(CaptureFailure::stopped(StopReason::Cancelled));
        }
        if let Some(failure) = self.script.prepare_failure {
            return Err(failure);
        }
        lock(&self.events).push(FakeEvent::Prepared);
        Ok(FakeCapture {
            protocol: self.protocol,
            request,
            stop,
            authority,
            remote: Arc::clone(&self.remote),
            script: self.script.clone(),
            events: Arc::clone(&self.events),
            unexited: Arc::clone(&self.unexited),
        })
    }
}

/// One fake capture. It keeps its request as a real transport does (the
/// target it names), though the fake serves one file whatever the path.
pub(crate) struct FakeCapture {
    protocol: CaptureProtocol,
    request: CaptureRequest,
    stop: FakeStop,
    authority: Arc<CaptureAuthority>,
    remote: Arc<Mutex<FakeRemote>>,
    script: FakeScript,
    events: Arc<Mutex<Vec<FakeEvent>>>,
    unexited: Arc<AtomicU32>,
}

impl FakeCapture {
    fn log(&self, event: FakeEvent) {
        lock(&self.events).push(event);
    }

    fn observe(&self) -> CaptureObservation {
        lock(&self.remote).observe()
    }

    fn read(&self, offset: u64, length: u64) -> Vec<u8> {
        lock(&self.remote).read(offset, length)
    }

    fn check_stop(&self) -> Result<(), CaptureFailure> {
        if self.stop.is_stopped() && !self.script.ignore_stop {
            return Err(CaptureFailure::stopped(StopReason::Cancelled));
        }
        Ok(())
    }

    async fn stall_if_due(&mut self, position: u64) -> Result<(), CaptureFailure> {
        if self.script.stall_after.is_some_and(|at| position >= at) {
            self.script.stall_after = None;
            self.log(FakeEvent::Stalled);
            self.stop.stopped().await;
            return Err(CaptureFailure::stopped(StopReason::Cancelled));
        }
        Ok(())
    }

    fn change_if_due(&mut self, position: u64) {
        if !self
            .script
            .change
            .as_ref()
            .is_some_and(|(at, _)| position >= *at)
        {
            return;
        }
        let Some((_, change)) = self.script.change.take() else {
            return;
        };
        let mut remote = lock(&self.remote);
        match change {
            FakeChange::Append(bytes) => {
                remote.content.extend_from_slice(&bytes);
                remote.bump_modified();
            }
            FakeChange::Truncate(length) => {
                remote
                    .content
                    .truncate(usize::try_from(length).unwrap_or(usize::MAX));
                remote.bump_modified();
            }
            FakeChange::Rewrite {
                at,
                bytes,
                restore_modified,
            } => {
                let start = usize::try_from(at).unwrap_or(usize::MAX);
                for (index, byte) in bytes.into_iter().enumerate() {
                    if let Some(slot) = remote.content.get_mut(start.saturating_add(index)) {
                        *slot = byte;
                    }
                }
                if !restore_modified {
                    remote.bump_modified();
                }
            }
        }
    }

    /// SFTP shape: pipelined requests inside the sink window, replies
    /// attributed by request, EOF before `size` fails, `READ` at `size` must
    /// be EOF.
    async fn pipelined(
        &mut self,
        sink: &mut CaptureSink,
        counters: &mut CaptureCounters,
    ) -> Result<(), CaptureFailure> {
        let LengthExpectation::Exact(size) = sink.expectation() else {
            return Err(CaptureFailure::transport(
                CaptureFailureCode::Protocol,
                "fake.sftpSize",
                None,
            ));
        };
        let chunk = self.script.chunk.clamp(1, sink.max_write_bytes());
        let mut short_reads = self.script.short_reads.clone();
        let mut next = 0u64;
        let mut outstanding: VecDeque<(u64, u64)> = VecDeque::new();
        loop {
            self.check_stop()?;
            while outstanding.len() < self.script.window.max(1) && next < size {
                let length = chunk.min(size - next);
                if next + length > sink.window_end() {
                    break;
                }
                outstanding.push_back((next, length));
                self.log(FakeEvent::Requested {
                    offset: next,
                    length,
                });
                counters.requests += 1;
                next += length;
            }
            if outstanding.is_empty() {
                break;
            }
            let mut batch: Vec<(u64, u64)> = outstanding.drain(..).collect();
            if self.script.reverse {
                batch.reverse();
            }
            for (offset, length) in batch {
                self.stall_if_due(sink.contiguous()).await?;
                self.check_stop()?;
                let mut data = self.read(offset, length);
                if data.is_empty() {
                    // SSH_FX_EOF before `size`: the file became shorter.
                    return Err(CaptureFailure::transport(
                        CaptureFailureCode::SourceChanged,
                        "fake.read",
                        Some(1),
                    ));
                }
                if let Some(index) = short_reads.iter().position(|(at, _)| *at == offset) {
                    let (_, returned) = short_reads.remove(index);
                    data.truncate(usize::try_from(returned.max(1)).unwrap_or(usize::MAX));
                }
                let received = data.len() as u64;
                sink.write_at(offset, &data).await?;
                if received < length {
                    counters.short_reads += 1;
                    counters.requests += 1;
                    outstanding.push_back((offset + received, length - received));
                    self.log(FakeEvent::Requested {
                        offset: offset + received,
                        length: length - received,
                    });
                }
                self.change_if_due(sink.contiguous());
            }
        }
        // `READ` at `size` must return `SSH_FX_EOF`; data means the file grew.
        counters.requests += 1;
        if !self.read(size, chunk).is_empty() {
            return Err(CaptureFailure::transport(
                CaptureFailureCode::SourceChanged,
                "fake.readAtSize",
                None,
            ));
        }
        Ok(())
    }

    /// FTPS shape: one in-order stream over exactly one data connection.
    async fn stream(
        &mut self,
        sink: &mut CaptureSink,
        counters: &mut CaptureCounters,
    ) -> Result<(), CaptureFailure> {
        let chunk = self.script.chunk.clamp(1, sink.max_write_bytes());
        counters.data_connections = 1;
        counters.requests += 1;
        let mut offset = 0u64;
        loop {
            self.stall_if_due(offset).await?;
            self.check_stop()?;
            let data = self.read(offset, chunk);
            if data.is_empty() {
                // The fake's authenticated end: close_notify, EOF, 226.
                return Ok(());
            }
            self.log(FakeEvent::Requested {
                offset,
                length: data.len() as u64,
            });
            sink.append(&data).await?;
            offset += data.len() as u64;
            self.change_if_due(offset);
        }
    }
}

impl CaptureOperation for FakeCapture {
    async fn run(
        &mut self,
        admission: CaptureAdmission,
    ) -> Result<CaptureTransferred, CaptureFailure> {
        if !self.script.skip_attempt {
            self.authority.admit_connection_attempt()?;
            self.log(FakeEvent::Attempted);
        }
        self.check_stop()?;
        if let Some(failure) = self.script.connect_failure {
            return Err(failure);
        }
        self.log(FakeEvent::Connected);
        let before = self.observe();
        self.log(FakeEvent::Observed);
        admission.check(&before)?;
        let mut sink = admission.admit(&before)?;
        self.log(FakeEvent::Admitted(sink.expectation()));
        let mut counters = CaptureCounters::default();
        match self.protocol {
            CaptureProtocol::Sftp => self.pipelined(&mut sink, &mut counters).await?,
            CaptureProtocol::Ftps => self.stream(&mut sink, &mut counters).await?,
        }
        let after = self.observe();
        if let Some(field) = before.first_difference(&after) {
            return Err(CaptureFailure::new(
                CaptureFailureCode::SourceChanged,
                super::CaptureDetail::Changed(field),
            ));
        }
        let mut checks = CaptureChecks::required(self.protocol);
        if let Some(omitted) = self.script.omit_check {
            checks = CaptureChecks::required(self.protocol)
                .iter()
                .filter(|check| *check != omitted)
                .fold(CaptureChecks::default(), CaptureChecks::with);
        }
        Ok(CaptureTransferred {
            sink,
            after,
            checks,
            counters,
        })
    }

    async fn finish(self, end: CaptureEnd) -> CaptureSettlement {
        let mut cost = WorkCost::default();
        if let Ok(ticket) = self
            .authority
            .admit_cleanup(CleanupAction::CloseOwnedChannel)
        {
            let spent = WorkCost {
                cleanup_calls: 1,
                cleanup_bytes: 64,
                ..WorkCost::default()
            };
            if self.authority.complete_cleanup(ticket, spent).is_ok() {
                cost.cleanup_calls += spent.cleanup_calls;
                cost.cleanup_bytes += spent.cleanup_bytes;
            }
        }
        if let Ok(ticket) = self.authority.admit_cleanup(CleanupAction::JoinOwnedTask) {
            let _ = self.authority.complete_cleanup(ticket, WorkCost::default());
        }
        self.log(FakeEvent::Finished {
            completed: end == CaptureEnd::Completed,
        });
        if self.script.quarantine {
            self.unexited.store(1, Ordering::SeqCst);
            return CaptureSettlement {
                resources: CaptureResources::Quarantined(Box::new(Unexited(Arc::clone(
                    &self.unexited,
                )))),
                cost,
            };
        }
        CaptureSettlement::released(cost)
    }
}

/// A task that has not exited: paid until the test lets it go.
struct Unexited(Arc<AtomicU32>);

impl RetainedOwnership for Unexited {
    fn live_resources(&self) -> LiveResources {
        let tasks = self.0.load(Ordering::SeqCst);
        LiveResources {
            tasks,
            sockets: tasks,
            ..LiveResources::default()
        }
    }
}
