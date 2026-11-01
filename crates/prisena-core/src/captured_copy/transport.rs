//! The transport seam, the capture authority and the kernel's run loop
//! (ADR-0242 items 2, 3, 8 and 9).
//!
//! A capture is a separate finite Host operation, not a `NamespaceWork`: its
//! transport implements `CaptureTransport` over the SFTP or FTPS Driver's own
//! connection, trust and cleanup code, and the kernel's `capture` drives it.
//! Like the Browser contract, no pending transport future is ever dropped: a
//! stop is a local request, and the kernel keeps polling until the transport
//! returns.

use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::workspace_browser::contract::{
    AuthorityId, BrowserClock, CleanupAction, CleanupAllowance, CleanupDispatchId, CleanupTicket,
    LiveResources, OperationId, RegisteredTicket, RetainedOwnership, StopHandle, StopReason, Tick,
    TicketRefusal, WorkCost, validate_registered_ticket,
};
use crate::workspace_browser::policy::{after, next_id};

use super::AuthorityRefusal;
use super::failure::{CaptureDetail, CaptureFailure, CaptureFailureCode, RequestRefusal};
use super::sink::{CaptureAdmission, CaptureSink};
use super::witness::{CaptureChecks, CaptureCounters, CaptureObservation, CapturedCopy, seal};
use super::{CaptureLimits, CaptureProtocol, CaptureRequest};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// UTC display milliseconds; never orders evidence or decides authority.
pub(super) fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

/// The tokio instant of a Tick in `clock`'s domain, never panicking. The SFTP
/// Driver has its own copy; the protocol-neutral kernel does not depend on a
/// Driver module, and the frozen contract cannot take a shared one.
fn instant_at(clock: &dyn BrowserClock, tick: Tick) -> tokio::time::Instant {
    let now = tokio::time::Instant::now();
    let remaining = Duration::from_millis(tick.0.saturating_sub(clock.now().0));
    now.checked_add(remaining)
        .or_else(|| now.checked_add(Duration::from_secs(24 * 3600)))
        .unwrap_or(now)
}

/// The debit of one foreground connection attempt against the original
/// Binding's budget (ADR-0240 item 10, ADR-0241 item 11: four per
/// Connection per minute, counted when the Driver's Authenticate step is
/// admitted, before DNS, TCP and the handshake). The rest of WP12a implements
/// it over the Browser scheduler as `ForegroundDirect`. A short synchronous
/// seam: no I/O, no await.
pub(crate) trait ConnectionAttempts: Send + Sync {
    /// Refusal: `connectionAttemptLimit` only when the implementation knows
    /// the budget is used up (for example through
    /// `Scheduler::fresh_connection_attempts_exhausted`); a request-rate or
    /// capacity refusal is `captureBusy`.
    fn admit(&self, now: Tick) -> Result<(), CaptureFailure>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Attempt {
    NotYet,
    Pending,
    Debited,
    Refused,
}

struct AuthorityState {
    attempt: Attempt,
    data_connections: u32,
    stop: Option<StopSignal>,
    cleanup_deadline: Tick,
    cleanup_started: bool,
    cleanup_calls: u64,
    cleanup_tasks: u32,
    cleanup_bytes: u64,
    tickets: Vec<RegisteredTicket<CleanupTicket>>,
    overrun: bool,
}

/// Cleanup facts the authority saw that the transport's own settlement may
/// not admit (ADR-0242 item 8): spending past a ticket's or the capture's
/// cleanup allowance, and tickets admitted but never completed.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct CleanupFaults {
    pub overrun: bool,
    pub unfinished_tickets: u32,
}

impl CleanupFaults {
    pub(crate) fn any(self) -> bool {
        self.overrun || self.unfinished_tickets > 0
    }
}

/// One capture's authority (ADR-0242 items 3, 7 and 8), derived from its
/// request: its frozen wall and cleanup deadline, its single connection
/// attempt, its data connections and its cleanup tickets.
///
/// Invariants:
/// - after a stop or the wall, no connection attempt or data connection is
///   admitted;
/// - at most one connection attempt is debited per capture; a refused or
///   repeated attempt is never retried (no automatic retry, research §7);
/// - data connections need the attempt and stay within
///   `CaptureProtocol::data_connections` (FTPS one, SFTP none);
/// - cleanup runs one ticket at a time, each within what remains of the
///   capture's cleanup allowance and before its cleanup deadline: the wall
///   plus grace, or one grace after the run ended if that is earlier
///   (`begin_cleanup`); a ticket completes once, and only with the facts it
///   was issued with; spending past an allowance is an overrun;
/// - it holds no credential, pin or copy.
pub(crate) struct CaptureAuthority {
    id: AuthorityId,
    capture: OperationId,
    protocol: CaptureProtocol,
    limits: CaptureLimits,
    clock: Arc<dyn BrowserClock>,
    deadline: Tick,
    attempts: Arc<dyn ConnectionAttempts>,
    state: Mutex<AuthorityState>,
}

impl CaptureAuthority {
    /// Freezes the wall from now: the caller creates it once it holds the
    /// capture's concurrency reservation and Binding operation permit.
    pub(crate) fn new(
        request: &CaptureRequest,
        clock: Arc<dyn BrowserClock>,
        attempts: Arc<dyn ConnectionAttempts>,
    ) -> Result<Arc<Self>, CaptureFailure> {
        let limits = *request.limits();
        limits.validate()?;
        let id = next_id().map_err(|_| {
            CaptureFailure::new(
                CaptureFailureCode::Busy,
                CaptureDetail::Authority(AuthorityRefusal::Identifiers),
            )
        })?;
        let deadline = after(clock.now(), limits.wall);
        Ok(Arc::new(Self {
            id: AuthorityId(id),
            capture: request.id(),
            protocol: request.protocol(),
            limits,
            clock,
            deadline,
            attempts,
            state: Mutex::new(AuthorityState {
                attempt: Attempt::NotYet,
                data_connections: 0,
                stop: None,
                cleanup_deadline: after(deadline, limits.cleanup.grace),
                cleanup_started: false,
                cleanup_calls: 0,
                cleanup_tasks: 0,
                cleanup_bytes: 0,
                tickets: Vec::new(),
                overrun: false,
            }),
        }))
    }

    pub(crate) fn capture(&self) -> OperationId {
        self.capture
    }

    pub(crate) fn protocol(&self) -> CaptureProtocol {
        self.protocol
    }

    pub(crate) fn limits(&self) -> &CaptureLimits {
        &self.limits
    }

    pub(crate) fn clock(&self) -> &dyn BrowserClock {
        &*self.clock
    }

    /// The capture's wall: every network wait of `prepare` and `run` ends by
    /// it.
    pub(crate) fn deadline(&self) -> Tick {
        self.deadline
    }

    /// The current cleanup deadline: `finish` sends nothing after it.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Native capture seam inspection; retained for independent transport and ownership validation"
        )
    )]
    pub(crate) fn cleanup_deadline(&self) -> Tick {
        lock(&self.state).cleanup_deadline
    }

    /// Binds the capture's stop state (the kernel's `capture` does this).
    /// False when the authority already belongs to another stop control.
    pub(super) fn attach_stop(&self, signal: StopSignal) -> bool {
        let mut state = lock(&self.state);
        match &state.stop {
            Some(existing) => existing.same_as(&signal),
            None => {
                state.stop = Some(signal);
                true
            }
        }
    }

    fn stop_reason(state: &AuthorityState) -> Option<StopReason> {
        state.stop.as_ref().and_then(StopSignal::reason)
    }

    /// Debits the capture's one foreground connection attempt. A transport
    /// calls it exactly once, at its Authenticate step, before DNS, TCP and
    /// the handshake (ADR-0242 item 3). After a stop it refuses with the
    /// stop's code and debits nothing.
    pub(crate) fn admit_connection_attempt(&self) -> Result<(), CaptureFailure> {
        let now = self.clock.now();
        {
            let mut state = lock(&self.state);
            if state.attempt != Attempt::NotYet {
                return Err(CaptureFailure::new(
                    CaptureFailureCode::Protocol,
                    CaptureDetail::Authority(AuthorityRefusal::AttemptRepeated),
                ));
            }
            if let Some(reason) = Self::stop_reason(&state) {
                state.attempt = Attempt::Refused;
                return Err(CaptureFailure::stopped(reason));
            }
            if now >= self.deadline {
                state.attempt = Attempt::Refused;
                return Err(CaptureFailure::new(
                    CaptureFailureCode::Deadline,
                    CaptureDetail::Authority(AuthorityRefusal::Deadline),
                ));
            }
            state.attempt = Attempt::Pending;
        }
        // The budget seam takes its own lock; ours is not held across it.
        let admitted = self.attempts.admit(now);
        lock(&self.state).attempt = if admitted.is_ok() {
            Attempt::Debited
        } else {
            Attempt::Refused
        };
        admitted
    }

    /// Whether this capture's connection attempt was debited.
    pub(crate) fn attempt_debited(&self) -> bool {
        lock(&self.state).attempt == Attempt::Debited
    }

    /// Admits one data connection (ADR-0242 item 7: an FTPS copy opens
    /// exactly one; SFTP none), after the connection attempt and before a
    /// stop or the wall. The seal counts these, not the transport's report.
    pub(crate) fn admit_data_connection(&self) -> Result<(), CaptureFailure> {
        let now = self.clock.now();
        let mut state = lock(&self.state);
        if let Some(reason) = Self::stop_reason(&state) {
            return Err(CaptureFailure::stopped(reason));
        }
        if now >= self.deadline {
            return Err(CaptureFailure::new(
                CaptureFailureCode::Deadline,
                CaptureDetail::Authority(AuthorityRefusal::Deadline),
            ));
        }
        if state.attempt != Attempt::Debited {
            return Err(CaptureFailure::new(
                CaptureFailureCode::Protocol,
                CaptureDetail::Authority(AuthorityRefusal::AttemptMissing),
            ));
        }
        if state.data_connections >= self.protocol.data_connections() {
            return Err(CaptureFailure::new(
                CaptureFailureCode::Protocol,
                CaptureDetail::Authority(AuthorityRefusal::DataConnection),
            ));
        }
        state.data_connections += 1;
        Ok(())
    }

    /// Data connections admitted so far.
    pub(crate) fn data_connections(&self) -> u32 {
        lock(&self.state).data_connections
    }

    /// Anchors the cleanup deadline at the end of the run (the kernel calls
    /// it before `finish`): one grace after now, or after the wall if that
    /// came first. Only the first call counts.
    pub(super) fn begin_cleanup(&self) {
        let now = self.clock.now();
        let mut state = lock(&self.state);
        if !state.cleanup_started {
            state.cleanup_started = true;
            state.cleanup_deadline = after(now.min(self.deadline), self.limits.cleanup.grace);
        }
    }

    /// One cleanup ticket (ADR-0242 item 8; ADR-0237 item 7; ADR-0236 item
    /// 7): one protocol message (none for a task join or a credential owner
    /// release), every remaining cleanup byte, and the cleanup deadline.
    pub(crate) fn admit_cleanup(
        &self,
        action: CleanupAction,
    ) -> Result<CleanupTicket, CaptureFailure> {
        let refused = || {
            CaptureFailure::new(
                CaptureFailureCode::Busy,
                CaptureDetail::Authority(AuthorityRefusal::CleanupCapacity),
            )
        };
        let tasks = u32::from(action == CleanupAction::JoinOwnedTask);
        let calls = u64::from(!matches!(
            action,
            CleanupAction::JoinOwnedTask | CleanupAction::ReleaseLocalCredentialOwner
        ));
        let now = self.clock.now();
        let mut state = lock(&self.state);
        let cleanup = self.limits.cleanup;
        if now >= state.cleanup_deadline
            || !state.tickets.is_empty()
            || state.cleanup_calls.saturating_add(calls) > cleanup.calls
            || state.cleanup_tasks.saturating_add(tasks) > cleanup.tasks
        {
            return Err(refused());
        }
        let id = next_id().map_err(|_| refused())?;
        state.cleanup_calls += calls;
        state.cleanup_tasks += tasks;
        let ticket = CleanupTicket {
            id: CleanupDispatchId(id),
            authority: self.id,
            operation: self.capture,
            action,
            allowance: CleanupAllowance {
                calls,
                bytes: cleanup.bytes.saturating_sub(state.cleanup_bytes),
                tasks,
                deadline: state.cleanup_deadline,
            },
        };
        state.tickets.push(RegisteredTicket {
            facts: copy_ticket(&ticket),
            consumed: false,
        });
        Ok(ticket)
    }

    /// Completes a ticket once with what its step actually moved.
    pub(crate) fn complete_cleanup(
        &self,
        ticket: CleanupTicket,
        cost: WorkCost,
    ) -> Result<(), TicketRefusal> {
        let mut state = lock(&self.state);
        let index = state
            .tickets
            .iter()
            .position(|registered| registered.facts.id == ticket.id);
        validate_registered_ticket(index.map(|index| &state.tickets[index]), &ticket)?;
        if let Some(index) = index {
            state.tickets.remove(index);
        }
        state.cleanup_calls = state
            .cleanup_calls
            .saturating_sub(ticket.allowance.calls)
            .saturating_add(cost.cleanup_calls);
        state.cleanup_bytes = state.cleanup_bytes.saturating_add(cost.cleanup_bytes);
        if cost.cleanup_bytes > ticket.allowance.bytes
            || cost.cleanup_calls > ticket.allowance.calls
            || state.cleanup_bytes > self.limits.cleanup.bytes
        {
            state.overrun = true;
        }
        Ok(())
    }

    /// Whether a cleanup step spent past its allowance.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Native capture seam inspection; retained for independent transport and ownership validation"
        )
    )]
    pub(crate) fn overrun(&self) -> bool {
        lock(&self.state).overrun
    }

    /// The cleanup faults so far: an overrun, and tickets not completed.
    pub(crate) fn cleanup_faults(&self) -> CleanupFaults {
        let state = lock(&self.state);
        CleanupFaults {
            overrun: state.overrun,
            unfinished_tickets: u32::try_from(state.tickets.len()).unwrap_or(u32::MAX),
        }
    }

    /// The transport's settlement, unless the authority saw a cleanup fault:
    /// then it is `Quarantined`, keeping the transport's owner and paying one
    /// task per unfinished ticket, which no one can complete any more.
    fn audit(&self, settlement: CaptureSettlement) -> CaptureSettlement {
        let faults = self.cleanup_faults();
        if !faults.any() {
            return CaptureSettlement {
                faults,
                ..settlement
            };
        }
        let inner = match settlement.resources {
            CaptureResources::Released => None,
            CaptureResources::Quarantined(owner) => Some(owner),
        };
        CaptureSettlement {
            resources: CaptureResources::Quarantined(Box::new(FaultedCleanup {
                inner,
                unfinished_tickets: faults.unfinished_tickets,
            })),
            cost: settlement.cost,
            faults,
        }
    }
}

fn copy_ticket(ticket: &CleanupTicket) -> CleanupTicket {
    CleanupTicket {
        id: ticket.id,
        authority: ticket.authority,
        operation: ticket.operation,
        action: ticket.action,
        allowance: ticket.allowance,
    }
}

/// A cleanup that faulted: the transport's remaining owner, if any, plus one
/// live task per ticket that was admitted and never completed.
struct FaultedCleanup {
    inner: Option<Box<dyn RetainedOwnership>>,
    unfinished_tickets: u32,
}

impl RetainedOwnership for FaultedCleanup {
    fn live_resources(&self) -> LiveResources {
        let inner = self
            .inner
            .as_ref()
            .map(|owner| owner.live_resources())
            .unwrap_or_default();
        LiveResources {
            tasks: inner.tasks.saturating_add(self.unfinished_tickets),
            ..inner
        }
    }
}

/// The kernel's record of a capture's stop (ADR-0242 item 8): the first
/// reason wins and is never cleared. The authority and the sink read it
/// before every attempt, data connection and write, and the sink also waits
/// on it while a copy write is in flight.
#[derive(Clone, Default)]
pub(crate) struct StopSignal(Arc<StopState>);

#[derive(Default)]
struct StopState {
    reason: Mutex<Option<StopReason>>,
    recorded: tokio::sync::Notify,
}

impl StopSignal {
    fn record(&self, reason: StopReason) {
        lock(&self.0.reason).get_or_insert(reason);
        self.0.recorded.notify_waiters();
    }

    pub(crate) fn reason(&self) -> Option<StopReason> {
        *lock(&self.0.reason)
    }

    /// Resolves with the first stop's reason, at once when one was already
    /// recorded. Cancel-safe.
    pub(crate) async fn stopped(&self) -> StopReason {
        loop {
            let recorded = self.0.recorded.notified();
            let mut recorded = std::pin::pin!(recorded);
            // Registered before the check, so a stop in between still wakes it.
            recorded.as_mut().enable();
            if let Some(reason) = self.reason() {
                return reason;
            }
            recorded.await;
        }
    }

    fn same_as(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Stops one capture (ADR-0242 item 8): Job cancel, Window close or quit,
/// revoke or delete of the Connection, the wall, capacity. The stop takes
/// effect locally at once: the kernel records its reason (the first wins)
/// before forwarding it to the transport's handle, the authority admits no
/// attempt or data connection, the sink accepts no further byte, and a
/// completion that arrives after it is refused. A vault lock is not a stop.
pub(crate) struct CaptureControl<S> {
    stop: S,
    signal: StopSignal,
}

impl<S: Clone> Clone for CaptureControl<S> {
    fn clone(&self) -> Self {
        Self {
            stop: self.stop.clone(),
            signal: self.signal.clone(),
        }
    }
}

impl<S: StopHandle> CaptureControl<S> {
    pub(crate) fn new(stop: S) -> Self {
        Self {
            stop,
            signal: StopSignal::default(),
        }
    }

    pub(crate) fn request_stop(&self, reason: StopReason) {
        self.signal.record(reason);
        self.stop.request_stop(reason);
    }

    /// The first stop reason, if any.
    pub(crate) fn reason(&self) -> Option<StopReason> {
        self.signal.reason()
    }

    /// A clone of the transport's own stop handle.
    pub(crate) fn stop_handle(&self) -> S {
        self.stop.clone()
    }

    /// A type-erased stop, for a caller that keeps captures of different
    /// transports in one table.
    pub(crate) fn stopper(&self) -> Arc<dyn Fn(StopReason) + Send + Sync> {
        let control = self.clone();
        Arc::new(move |reason| control.request_stop(reason))
    }

    pub(super) fn signal(&self) -> StopSignal {
        self.signal.clone()
    }
}

/// One protocol's capture transport (ADR-0242 items 2 to 4 and 8), built over
/// its Driver's connection, trust and cleanup code: WP12b for SFTP, WP12c for
/// FTPS. Entry points borrow shared state; per-capture state belongs to the
/// returned operation. The caller (WP12f) holds the capture's concurrency
/// reservation and the Binding's operation permit for the whole capture,
/// quarantine included; a transport never acquires them.
pub(crate) trait CaptureTransport: Send + Sync + 'static {
    type Stop: StopHandle;
    type Capture: CaptureOperation;

    fn protocol(&self) -> CaptureProtocol;

    /// Created before `prepare`, so a stop reaches every later step.
    fn new_stop_handle(&self, capture: OperationId) -> Self::Stop;

    /// Local only, no network I/O (item 3). Admits the request for this
    /// transport (protocol bounds such as FTP's CR/LF or SFTP's rekey-safe
    /// bytes) and acquires the original Binding's vault-static material once
    /// (`CaptureFailure::from_sftp_acquisition` / `from_browser`
    /// map refusals). The material must carry the confirmed pin; an FTPS
    /// capture without a trusted certificate reads no vault material. The
    /// wall bounds it: the kernel requests a `Deadline` stop and keeps
    /// polling. Returns only after every task it started has exited, so a
    /// refusal holds nothing. A vault lock after acquisition does not stop
    /// the capture.
    fn prepare(
        &self,
        request: CaptureRequest,
        stop: Self::Stop,
        authority: Arc<CaptureAuthority>,
    ) -> impl Future<Output = Result<Self::Capture, CaptureFailure>> + Send;
}

/// One prepared capture. After a successful `prepare` the kernel calls
/// `run` at most once (not at all when a stop arrived while `prepare` ran)
/// and then `finish` exactly once.
pub(crate) trait CaptureOperation: Send + Sized + 'static {
    /// The transfer (items 3, 4 and 7), in this order:
    /// 0. return at once if a stop was requested;
    /// 1. `CaptureAuthority::admit_connection_attempt`, before DNS and TCP;
    /// 2. one new connection dedicated to this capture (never a browsing
    ///    connection), within `CaptureLimits::connect` and
    ///    `handshake_input_bytes`, authenticated with the confirmed pin;
    /// 3. the pre-observation: SFTP passes its `LSTAT` to
    ///    `CaptureAdmission::check` (refused before `OPEN`), then its
    ///    handle's `FSTAT` to `admit`; FTPS admits its `MLST`-plus-`SIZE`
    ///    observation. Admission precedes any data byte;
    /// 4. every data byte through the sink, data requests only below
    ///    `CaptureSink::window_end`; SFTP revalidates the handle's `FSTAT`
    ///    with `CaptureSink::revalidate` after each `revalidation_bytes`, and
    ///    FTPS opens its one data connection through
    ///    `CaptureAuthority::admit_data_connection`. Each
    ///    `CaptureSink::write_at` is awaited to completion: its bytes count
    ///    as accepted only when it returns `Ok`. Dropping a write future
    ///    before then abandons the capture (the sink is poisoned,
    ///    `captureIncomplete`); after a stop a write returns promptly, so a
    ///    transport awaits it rather than dropping it;
    /// 5. the protocol's after-checks, then `CaptureTransferred` naming the
    ///    checks passed.
    ///
    /// Not cancel-safe: the kernel never drops it. After a stop it returns
    /// promptly with `CaptureFailure::stopped`. Every network wait ends by
    /// `CaptureAuthority::deadline`. A failure drops the sink, which frees the
    /// copy.
    fn run(
        &mut self,
        admission: CaptureAdmission,
    ) -> impl Future<Output = Result<CaptureTransferred, CaptureFailure>> + Send;

    /// Settles every owned resource, each step under its own cleanup ticket
    /// (item 8), by `CaptureAuthority::cleanup_deadline`. SFTP collects
    /// outstanding replies, `CLOSE`s and awaits its `STATUS`, retires the
    /// channel EOF-first, disconnects and joins; FTPS closes the data
    /// connection, sends `ABOR`, waits for the `NOOP` sentinel, then `QUIT`s
    /// or retires. Returns `Released` only after the actual exit; work that
    /// has not exited stays paid as `Quarantined`. An overrun or an
    /// unfinished ticket makes the kernel report `Quarantined` regardless.
    fn finish(self, end: CaptureEnd) -> impl Future<Output = CaptureSettlement> + Send;
}

/// What a successful `run` hands back (ADR-0242 item 4): the admitted sink
/// holding every byte, the final observation, the checks it passed and its
/// counters. The pre-observation is the sink's admitted one, so a transport
/// cannot admit one observation and report another.
#[derive(Debug)]
pub(crate) struct CaptureTransferred {
    pub sink: CaptureSink,
    pub after: CaptureObservation,
    pub checks: CaptureChecks,
    pub counters: CaptureCounters,
}

/// How the run ended, for `finish` (ADR-0242 item 8). `Failed` carries a
/// stop's failure too, including a stop that arrived while `prepare` ran.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CaptureEnd {
    Completed,
    Failed(CaptureFailure),
}

/// What remains after `finish` (ADR-0242 item 8).
pub(crate) enum CaptureResources {
    /// Every task joined and every socket released.
    Released,
    /// Work that has not exited, an overrun or an unfinished ticket: still
    /// paid by its owner until its live resources reach zero; never released
    /// on a timer. The caller counts it against the Connection's quarantine
    /// limit.
    Quarantined(Box<dyn RetainedOwnership>),
}

/// One capture's settlement (ADR-0242 item 8). Invariant: `Released` holds no
/// live resource and has no cleanup fault; a `Quarantined` owner reports its
/// own live resources until they actually reach zero.
pub(crate) struct CaptureSettlement {
    pub resources: CaptureResources,
    /// What the capture's network work and cleanup cost.
    pub cost: WorkCost,
    /// What the authority saw; set by the kernel.
    pub faults: CleanupFaults,
}

impl CaptureSettlement {
    pub(crate) fn released(cost: WorkCost) -> Self {
        Self {
            resources: CaptureResources::Released,
            cost,
            faults: CleanupFaults::default(),
        }
    }

    pub(crate) fn quarantined(owner: Box<dyn RetainedOwnership>, cost: WorkCost) -> Self {
        Self {
            resources: CaptureResources::Quarantined(owner),
            cost,
            faults: CleanupFaults::default(),
        }
    }

    /// Live resources still paid: zero once released.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Native capture seam inspection; retained for independent transport and ownership validation"
        )
    )]
    pub(crate) fn live(&self) -> LiveResources {
        match &self.resources {
            CaptureResources::Released => LiveResources::default(),
            CaptureResources::Quarantined(owner) => owner.live_resources(),
        }
    }
}

/// The result of one capture and the settlement of its resources (ADR-0242
/// items 8 and 9). A failed or refused capture delivers nothing; its copy is
/// already freed. A successful one still waits for WP12f's checks before
/// delivery.
pub(crate) struct CaptureOutcome {
    pub result: Result<CapturedCopy, CaptureFailure>,
    pub settlement: CaptureSettlement,
}

impl CaptureOutcome {
    fn refused(failure: CaptureFailure) -> Self {
        Self {
            result: Err(failure),
            settlement: CaptureSettlement::released(WorkCost::default()),
        }
    }
}

/// Runs one capture to settlement (ADR-0242 items 2 to 5, 8 and 9).
///
/// - The request, transport, authority, admission and stop control must
///   belong to the same capture: the authority and admission are derived
///   from this request (same id and limits), and the authority binds to
///   this control's stop state. Anything else is an internal fault
///   (`protocol`). A stop requested before the start prepares nothing.
/// - The wall bounds `prepare` and `run`: at it the kernel requests a
///   `Deadline` stop and keeps polling, never dropping the future.
/// - A stop that arrives while `prepare` runs means `run` is not called;
///   `finish` still is, exactly once, after the cleanup deadline is anchored
///   at the end of the run.
/// - Once a stop was requested, its reason decides the result, even when the
///   transport completed afterwards (late completions are refused).
/// - Cancellation timing: the caller (WP12f) may publish `canceled` as soon
///   as it requests the stop; this future keeps running on the capture
///   runtime until the settlement (never aborted or dropped), which may take
///   up to one cleanup grace after the run returns.
/// - The caller still checks, before delivery, that the Binding is current
///   and unrevoked and the quota lease valid (WP12f).
pub(crate) async fn capture<T: CaptureTransport>(
    transport: &T,
    request: CaptureRequest,
    control: CaptureControl<T::Stop>,
    authority: Arc<CaptureAuthority>,
    mut admission: CaptureAdmission,
) -> CaptureOutcome {
    let started_at = unix_ms();
    let same_capture = request.protocol() == transport.protocol()
        && authority.capture() == request.id()
        && authority.protocol() == request.protocol()
        && authority.limits() == request.limits()
        && admission.capture() == request.id()
        && admission.limits() == request.limits();
    if !same_capture || !authority.attach_stop(control.signal()) {
        return CaptureOutcome::refused(CaptureFailure::request(
            CaptureFailureCode::Protocol,
            RequestRefusal::Mismatch,
        ));
    }
    if let Some(reason) = control.reason() {
        return CaptureOutcome::refused(CaptureFailure::stopped(reason));
    }
    admission.attach_stop(control.signal());
    let prepared = until_complete(
        transport.prepare(
            request.clone(),
            control.stop_handle(),
            Arc::clone(&authority),
        ),
        &control,
        &authority,
    )
    .await;
    let mut operation = match prepared {
        Ok(operation) => operation,
        Err(failure) => {
            return CaptureOutcome::refused(
                control.reason().map_or(failure, CaptureFailure::stopped),
            );
        }
    };
    let ran = match control.reason() {
        Some(reason) => Err(CaptureFailure::stopped(reason)),
        None => until_complete(operation.run(admission), &control, &authority).await,
    };
    authority.begin_cleanup();
    let end = match &ran {
        Ok(_) => CaptureEnd::Completed,
        Err(failure) => CaptureEnd::Failed(*failure),
    };
    let settlement = authority.audit(operation.finish(end).await);
    let result = match (ran, control.reason()) {
        (_, Some(reason)) => Err(CaptureFailure::stopped(reason)),
        (Err(failure), None) => Err(failure),
        (Ok(transferred), None) => seal(&request, transferred, &authority, started_at).await,
    };
    CaptureOutcome { result, settlement }
}

/// Polls `future` to completion; at the wall, requests a `Deadline` stop once
/// and keeps polling. Never drops `future`.
async fn until_complete<F: Future, S: StopHandle>(
    future: F,
    control: &CaptureControl<S>,
    authority: &CaptureAuthority,
) -> F::Output {
    let mut future = std::pin::pin!(future);
    let deadline = instant_at(authority.clock(), authority.deadline());
    let mut expired = false;
    loop {
        tokio::select! {
            biased;
            output = &mut future => return output,
            () = tokio::time::sleep_until(deadline), if !expired => {
                expired = true;
                control.request_stop(StopReason::Deadline);
            }
        }
    }
}
