//! The transport seam, the capture authority and the kernel's run loop
//! (ADR-0242 items 2, 3, 8 and 9).
//!
//! A capture is a separate finite Host operation, not a `NamespaceWork`: its
//! transport implements `CaptureTransport` over the SFTP or FTPS Driver's own
//! connection, trust and cleanup code, and the kernel's `capture` drives it
//! through prepare, run and finish exactly once each. Like the Browser
//! contract, no pending transport future is ever dropped: a stop is a local
//! request, and the kernel keeps polling until the transport returns.

use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::workspace_browser::contract::{
    AuthorityId, BrowserClock, CleanupAction, CleanupAllowance, CleanupDispatchId, CleanupTicket,
    LiveResources, OperationId, RegisteredTicket, RetainedOwnership, StopHandle, StopReason, Tick,
    TicketRefusal, WorkCost, validate_registered_ticket,
};
use crate::workspace_browser::policy::{after, next_id};

use super::failure::{
    AuthorityRefusal, CaptureDetail, CaptureFailure, CaptureFailureCode, RequestRefusal,
};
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

/// The tokio instant of a Tick in `clock`'s domain (saturating).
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
    /// Refusal: `connectionAttemptLimit` when the budget is used up.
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
    cleanup_calls: u64,
    cleanup_tasks: u32,
    cleanup_bytes: u64,
    tickets: Vec<RegisteredTicket<CleanupTicket>>,
    overrun: bool,
}

/// One capture's authority (ADR-0242 items 3 and 8): its frozen wall and
/// cleanup deadline, its single connection attempt and its cleanup tickets.
///
/// Invariants:
/// - at most one connection attempt is debited per capture, and only before
///   the wall; a refused or repeated attempt is never retried (no automatic
///   retry, research §7);
/// - cleanup runs one ticket at a time, each within what remains of the
///   capture's cleanup allowance and before its cleanup deadline; a ticket
///   completes once, and only with the facts it was issued with
///   (`validate_registered_ticket`); spending past an allowance marks the
///   capture overrun;
/// - it holds no credential, pin or copy.
pub(crate) struct CaptureAuthority {
    id: AuthorityId,
    capture: OperationId,
    clock: Arc<dyn BrowserClock>,
    deadline: Tick,
    cleanup: CleanupAllowance,
    attempts: Arc<dyn ConnectionAttempts>,
    state: Mutex<AuthorityState>,
}

impl CaptureAuthority {
    /// Freezes the wall from now: create it once the capture holds its
    /// concurrency reservation.
    pub(crate) fn new(
        capture: OperationId,
        limits: &CaptureLimits,
        clock: Arc<dyn BrowserClock>,
        attempts: Arc<dyn ConnectionAttempts>,
    ) -> Result<Arc<Self>, CaptureFailure> {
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
            capture,
            clock,
            deadline,
            cleanup: CleanupAllowance {
                calls: limits.cleanup.calls,
                bytes: limits.cleanup.bytes,
                tasks: limits.cleanup.tasks,
                deadline: after(deadline, limits.cleanup.grace),
            },
            attempts,
            state: Mutex::new(AuthorityState {
                attempt: Attempt::NotYet,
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

    pub(crate) fn clock(&self) -> &dyn BrowserClock {
        &*self.clock
    }

    /// The capture's wall: every network wait of `run` ends by it.
    pub(crate) fn deadline(&self) -> Tick {
        self.deadline
    }

    /// The wall plus the cleanup grace: `finish` sends nothing after it.
    pub(crate) fn cleanup_deadline(&self) -> Tick {
        self.cleanup.deadline
    }

    /// Debits the capture's one foreground connection attempt. A transport
    /// calls it exactly once, at its Authenticate step, before DNS, TCP and
    /// the handshake (ADR-0242 item 3).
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
        let mut state = lock(&self.state);
        if self.clock.now() >= self.cleanup.deadline
            || !state.tickets.is_empty()
            || state.cleanup_calls.saturating_add(calls) > self.cleanup.calls
            || state.cleanup_tasks.saturating_add(tasks) > self.cleanup.tasks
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
                bytes: self.cleanup.bytes.saturating_sub(state.cleanup_bytes),
                tasks,
                deadline: self.cleanup.deadline,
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
            || state.cleanup_bytes > self.cleanup.bytes
        {
            state.overrun = true;
        }
        Ok(())
    }

    /// Whether a cleanup step spent past its allowance.
    pub(crate) fn overrun(&self) -> bool {
        lock(&self.state).overrun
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

/// The kernel's record of a capture's stop (ADR-0242 item 8): the first
/// reason wins and is never cleared. The sink reads it before every write.
#[derive(Clone, Default)]
pub(crate) struct StopSignal(Arc<Mutex<Option<StopReason>>>);

impl StopSignal {
    fn record(&self, reason: StopReason) {
        lock(&self.0).get_or_insert(reason);
    }

    pub(crate) fn reason(&self) -> Option<StopReason> {
        *lock(&self.0)
    }
}

/// Stops one capture (ADR-0242 item 8): Job cancel, Window close or quit,
/// revoke or delete of the Connection, the wall, capacity. The stop takes
/// effect locally at once: the kernel records its reason (the first wins)
/// before forwarding it to the transport's handle, the sink accepts no
/// further byte, and a completion that arrives after it is refused. A vault
/// lock is not a stop.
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

    pub(super) fn signal(&self) -> StopSignal {
        self.signal.clone()
    }
}

/// One protocol's capture transport (ADR-0242 items 2 to 4 and 8), built over
/// its Driver's connection, trust and cleanup code: WP12b for SFTP, WP12c for
/// FTPS. Entry points borrow shared state; per-capture state belongs to the
/// returned operation.
pub(crate) trait CaptureTransport: Send + Sync + 'static {
    type Stop: StopHandle;
    type Capture: CaptureOperation;

    fn protocol(&self) -> CaptureProtocol;

    /// Created before `prepare`, so a stop reaches every later step.
    fn new_stop_handle(&self, capture: OperationId) -> Self::Stop;

    /// Local only, no network I/O (item 3). Admits the request for this
    /// transport (protocol bounds such as FTP's CR/LF or SFTP's rekey-safe
    /// bytes), takes one of the Binding's operation permits and acquires the
    /// original Binding's vault-static material once. The material must carry
    /// the confirmed pin; an FTPS capture without a trusted certificate reads
    /// no vault material. Returns only after every task it started has
    /// exited, so a refusal holds nothing. A vault lock after acquisition does
    /// not stop the capture.
    fn prepare(
        &self,
        request: CaptureRequest,
        stop: Self::Stop,
        authority: Arc<CaptureAuthority>,
    ) -> impl Future<Output = Result<Self::Capture, CaptureFailure>> + Send;
}

/// One prepared capture: run once, then finish once.
pub(crate) trait CaptureOperation: Send + Sized + 'static {
    /// The transfer (items 3, 4 and 7), in this order:
    /// 1. `CaptureAuthority::admit_connection_attempt`, before DNS and TCP;
    /// 2. one new connection dedicated to this capture (never a browsing
    ///    connection), authenticated with the confirmed pin;
    /// 3. the pre-observation, refused through `CaptureAdmission::check` as
    ///    soon as it is known (SFTP: before `OPEN`), then admitted with
    ///    `CaptureAdmission::admit`, before any data byte is read;
    /// 4. every data byte through the sink, requesting only below
    ///    `CaptureSink::window_end`;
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
    /// (item 8). SFTP collects outstanding replies, `CLOSE`s and awaits its
    /// `STATUS`, retires the channel EOF-first, disconnects and joins; FTPS
    /// closes the data connection, sends `ABOR`, waits for the `NOOP`
    /// sentinel, then `QUIT`s or retires. Returns `Released` only after the
    /// actual exit; work that has not exited stays paid as `Quarantined`.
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

/// How `run` ended, for `finish` (ADR-0242 item 8).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CaptureEnd {
    Completed,
    Failed(CaptureFailure),
}

/// What remains after `finish` (ADR-0242 item 8).
pub(crate) enum CaptureResources {
    /// Every task joined and every socket and permit released.
    Released,
    /// Work that has not exited, still paid by its original owner until its
    /// live resources reach zero; never released on a timer.
    Quarantined(Box<dyn RetainedOwnership>),
}

/// One capture's settlement (ADR-0242 item 8). Invariant: `Released` holds no
/// live resource; a `Quarantined` owner reports its own live resources until
/// they actually reach zero.
pub(crate) struct CaptureSettlement {
    pub resources: CaptureResources,
    /// What the capture's network work and cleanup cost.
    pub cost: WorkCost,
}

impl CaptureSettlement {
    pub(crate) fn released(cost: WorkCost) -> Self {
        Self {
            resources: CaptureResources::Released,
            cost,
        }
    }

    /// Live resources still paid: zero once released.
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

/// Runs one capture to settlement (ADR-0242 items 2 to 5, 8 and 9): prepare,
/// run and finish exactly once each, then seal.
///
/// - The request, transport and authority must name the same protocol and
///   capture; a stop requested before the start prepares nothing.
/// - At the wall the kernel requests a `Deadline` stop and keeps polling.
/// - Once a stop was requested, its reason decides the result, even when the
///   transport completed afterwards (late completions are refused).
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
    if request.protocol() != transport.protocol() || authority.capture() != request.id() {
        return CaptureOutcome::refused(CaptureFailure::request(
            CaptureFailureCode::UnsupportedPath,
            RequestRefusal::Mismatch,
        ));
    }
    if let Some(reason) = control.reason() {
        return CaptureOutcome::refused(CaptureFailure::stopped(reason));
    }
    admission.attach_stop(control.signal());
    let mut operation = match transport
        .prepare(
            request.clone(),
            control.stop_handle(),
            Arc::clone(&authority),
        )
        .await
    {
        Ok(operation) => operation,
        Err(failure) => {
            return CaptureOutcome::refused(
                control.reason().map_or(failure, CaptureFailure::stopped),
            );
        }
    };
    let ran = until_complete(operation.run(admission), &control, &authority).await;
    let end = match &ran {
        Ok(_) => CaptureEnd::Completed,
        Err(failure) => CaptureEnd::Failed(*failure),
    };
    let settlement = operation.finish(end).await;
    let result = match (ran, control.reason()) {
        (_, Some(reason)) => Err(CaptureFailure::stopped(reason)),
        (Err(failure), None) => Err(failure),
        (Ok(transferred), None) => seal(&request, transferred, &authority, started_at).await,
    };
    CaptureOutcome { result, settlement }
}

/// Polls `run` to completion; at the wall, requests a `Deadline` stop once
/// and keeps polling. Never drops `run`.
async fn until_complete<F: Future, S: StopHandle>(
    run: F,
    control: &CaptureControl<S>,
    authority: &CaptureAuthority,
) -> F::Output {
    let mut run = std::pin::pin!(run);
    let deadline = instant_at(authority.clock(), authority.deadline());
    let mut expired = false;
    loop {
        tokio::select! {
            biased;
            output = &mut run => return output,
            () = tokio::time::sleep_until(deadline), if !expired => {
                expired = true;
                control.request_stop(StopReason::Deadline);
            }
        }
    }
}
