//! Driver-level design tests: prepare → begin → next → finish over a
//! scripted in-memory SFTP server and transport (no network), with a
//! registering test authority. Container runs (`harness.rs`) supply the
//! protocol-library evidence against OpenSSH.

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::keys::ssh_key::rand_core::{TryCryptoRng, TryRng};
use tokio::sync::mpsc;
use tokio::time::Instant;
use zeroize::Zeroizing;

use super::super::super::contract::*;
use super::super::super::wire::*;
use super::account::{ExitGuard, ExitWatch, exit_pair};
use super::credential::tests::{binding, generated_key, synthetic_rsa_key};
use super::credential::{SftpEndpoint, SftpSecret};
use super::engine::{Pipe, PipeError, PipeEvent};
use super::transport::{
    Closed, ConnectFailure, ConnectRequest, SftpConnection, SftpTransport, Traffic,
};
use super::trust::{self, HostKeyDecision, HostKeyPin, ObservedHostKey};
use super::wire;
use super::*;

/// rand_core 0.10 over the OS generator (getrandom), for runtime keys.
pub(super) struct OsRng;

impl TryRng for OsRng {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        let mut bytes = [0u8; 4];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        let mut bytes = [0u8; 8];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, destination: &mut [u8]) -> Result<(), Infallible> {
        getrandom::fill(destination).expect("operating-system randomness");
        Ok(())
    }
}

impl TryCryptoRng for OsRng {}

// ---- registering test authority ---------------------------------------------

#[derive(Clone, Debug, Eq, PartialEq)]
struct DispatchFacts {
    id: DispatchId,
    authority: AuthorityId,
    operation: OperationId,
    owner: NativeOwner,
    directory_epoch: DirectoryBindingEpoch,
    capability_epoch: CapabilityEpoch,
    generation: Option<GenerationId>,
    dispatched_at: Tick,
    deadline: Tick,
    rule: CompletionRule,
}

impl DispatchFacts {
    fn of(ticket: &DispatchTicket) -> Self {
        Self {
            id: ticket.id,
            authority: ticket.authority,
            operation: ticket.operation,
            owner: ticket.owner.clone(),
            directory_epoch: ticket.directory_epoch,
            capability_epoch: ticket.capability_epoch,
            generation: ticket.generation,
            dispatched_at: ticket.dispatched_at,
            deadline: ticket.deadline,
            rule: ticket.rule,
        }
    }
}

#[derive(Default)]
struct AuthorityState {
    deny_deliveries: bool,
    dispatches: HashMap<u64, RegisteredTicket<DispatchFacts>>,
    cleanups: HashMap<u64, RegisteredTicket<CleanupAction>>,
    intents: Vec<AccessAction>,
    observed: u64,
    refused: u64,
    invalid: u64,
    cleanup_admitted: Vec<CleanupAction>,
    request_cost: WorkCost,
    cleanup_cost: WorkCost,
    settled: Vec<SettlementFacts>,
}

fn sum_cost(total: &mut WorkCost, delta: &WorkCost) {
    total.authentications += delta.authentications;
    total.logical_requests += delta.logical_requests;
    total.physical_attempts += delta.physical_attempts;
    total.retries += delta.retries;
    total.read_ahead += delta.read_ahead;
    total.source_bytes += delta.source_bytes;
    total.late_bytes += delta.late_bytes;
    total.decoded_bytes += delta.decoded_bytes;
    total.entries += delta.entries;
    total.cleanup_calls += delta.cleanup_calls;
    total.cleanup_bytes += delta.cleanup_bytes;
}

/// Registers every ticket once, validates its exact facts on completion and
/// returns Observed evidence; knobs refuse completions or cleanup, or narrow
/// each cleanup ticket's allowance.
pub(super) struct TestAuthority {
    clock: Arc<dyn BrowserClock>,
    next_id: AtomicU64,
    sequence: AtomicU64,
    /// Refuse every completion after this many Observed ones.
    pub refuse_after: Option<u64>,
    /// Cleanup tickets admitted before refusing (None: unlimited).
    pub cleanup_allowance: Option<usize>,
    /// Calls, bytes and tasks each cleanup ticket allows.
    pub ticket_allowance: CleanupAllowance,
    /// Each cleanup ticket's deadline this long after its admission (None:
    /// `ticket_allowance.deadline`).
    pub ticket_wait: Option<Duration>,
    reject_cleanup_completion: bool,
    state: Mutex<AuthorityState>,
}

const AUTHORITY: AuthorityId = AuthorityId(7);

impl TestAuthority {
    pub(super) fn new(clock: Arc<dyn BrowserClock>) -> Self {
        Self {
            clock,
            next_id: AtomicU64::new(1),
            sequence: AtomicU64::new(1),
            refuse_after: None,
            cleanup_allowance: None,
            ticket_allowance: CleanupAllowance {
                calls: 8,
                bytes: 64 * 1024,
                tasks: 1,
                deadline: Tick(u64::MAX),
            },
            ticket_wait: None,
            reject_cleanup_completion: false,
            state: Mutex::default(),
        }
    }

    /// Sum of every completed dispatch's cost, as the authority debited it.
    pub(super) fn request_cost(&self) -> WorkCost {
        self.with(|state| state.request_cost)
    }

    /// Sum of every completed cleanup ticket's cost.
    pub(super) fn cleanup_cost(&self) -> WorkCost {
        self.with(|state| state.cleanup_cost)
    }

    fn with<R>(&self, f: impl FnOnce(&mut AuthorityState) -> R) -> R {
        f(&mut self.state.lock().unwrap())
    }

    pub(super) fn outstanding_dispatches(&self) -> usize {
        self.with(|state| {
            state
                .dispatches
                .values()
                .filter(|ticket| !ticket.consumed)
                .count()
        })
    }

    pub(super) fn settled(&self) -> Vec<SettlementFacts> {
        self.with(|state| state.settled.clone())
    }

    pub(super) fn cleanup_admitted(&self) -> Vec<CleanupAction> {
        self.with(|state| state.cleanup_admitted.clone())
    }

    pub(super) fn intents(&self) -> Vec<AccessAction> {
        self.with(|state| state.intents.clone())
    }

    pub(super) fn invalid(&self) -> u64 {
        self.with(|state| state.invalid)
    }
}

impl OperationAuthority for TestAuthority {
    fn clock(&self) -> &dyn crate::workspace_browser::contract::BrowserClock {
        &*self.clock
    }
    fn admit_delivery(&self, ticket: &DispatchTicket) -> Result<(), Box<RefusedResult>> {
        if self.with(|state| {
            validate_registered_ticket(
                state.dispatches.get(&ticket.id.0),
                &DispatchFacts::of(ticket),
            )
            .is_ok()
                && !state.deny_deliveries
                && !self
                    .refuse_after
                    .is_some_and(|after| state.observed >= after)
        }) && self.clock().now() < ticket.deadline
        {
            Ok(())
        } else {
            Err(Box::new(RefusedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                failure: crate::workspace_browser::policy::failure(BrowserErrorCode::Revoked),
                cost: WorkCost::default(),
            }))
        }
    }

    fn admit_request(
        &self,
        operation: &OperationSlice,
        intent: RequestIntent,
    ) -> Result<DispatchTicket, BrowserFailure> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let ticket = DispatchTicket {
            id: DispatchId(id),
            authority: AUTHORITY,
            operation: operation.id,
            owner: operation.owner.clone(),
            directory_epoch: operation.directory.directory_epoch,
            capability_epoch: operation.capability_epoch,
            generation: operation.generation.map(|generation| generation.id),
            dispatched_at: self.clock.now(),
            deadline: operation.completion_rule.attempt_deadline(
                intent.requested_deadline,
                operation.deadline,
                None,
            ),
            rule: operation.completion_rule,
        };
        self.with(|state| {
            state.intents.push(intent.action);
            state.dispatches.insert(
                id,
                RegisteredTicket {
                    facts: DispatchFacts::of(&ticket),
                    consumed: false,
                },
            );
        });
        Ok(ticket)
    }

    fn complete_request(
        &self,
        ticket: DispatchTicket,
        outcome: RequestOutcome,
    ) -> CompletionDecision {
        let facts = DispatchFacts::of(&ticket);
        let refuse_after = self.refuse_after;
        self.with(|state| {
            if let Err(refusal) =
                validate_registered_ticket(state.dispatches.get(&ticket.id.0), &facts)
            {
                state.invalid += 1;
                return CompletionDecision::InvalidTicket(refusal);
            }
            if let Some(registered) = state.dispatches.get_mut(&ticket.id.0) {
                registered.consumed = true;
            }
            sum_cost(&mut state.request_cost, &outcome.cost);
            if refuse_after.is_some_and(|after| state.observed >= after) {
                state.refused += 1;
                return CompletionDecision::Refused(RefusedResult {
                    operation: ticket.operation,
                    dispatch: ticket.id,
                    failure: BrowserFailure {
                        qualification_reason: None,
                        omissions: Default::default(),
                        code: BrowserErrorCode::Revoked,
                        limiting_axis: None,
                    },
                    cost: outcome.cost,
                });
            }
            state.observed += 1;
            CompletionDecision::Observed(ObservedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                evidence: ObservationEvidence {
                    interval: ObservationInterval {
                        start: ticket.dispatched_at,
                        end: outcome.completed_at.max(ticket.dispatched_at),
                    },
                    native_sequence: NativeObservationSequence(
                        self.sequence.fetch_add(1, Ordering::SeqCst),
                    ),
                    entry_generation: None,
                    directory_epoch: ticket.directory_epoch,
                    capability_epoch: ticket.capability_epoch,
                },
            })
        })
    }

    fn admit_cleanup(
        &self,
        operation: OperationId,
        action: CleanupAction,
    ) -> Result<CleanupTicket, BrowserFailure> {
        let allowance = self.cleanup_allowance;
        let mut granted = self.ticket_allowance;
        if let Some(wait) = self.ticket_wait {
            let wait = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX);
            granted.deadline = Tick(self.clock.now().0.saturating_add(wait));
        }
        self.with(|state| {
            if allowance.is_some_and(|allowance| state.cleanup_admitted.len() >= allowance) {
                return Err(BrowserFailure {
                    qualification_reason: None,
                    omissions: Default::default(),
                    code: BrowserErrorCode::Limit,
                    limiting_axis: Some(BrowserLimitReason::ResourceCapacity),
                });
            }
            let id = self.next_id.fetch_add(1, Ordering::SeqCst);
            state.cleanup_admitted.push(action);
            state.cleanups.insert(
                id,
                RegisteredTicket {
                    facts: action,
                    consumed: false,
                },
            );
            Ok(CleanupTicket {
                id: CleanupDispatchId(id),
                authority: AUTHORITY,
                operation,
                action,
                allowance: granted,
            })
        })
    }

    fn complete_cleanup(&self, ticket: CleanupTicket, cost: WorkCost) -> Result<(), TicketRefusal> {
        self.with(|state| {
            validate_registered_ticket(state.cleanups.get(&ticket.id.0), &ticket.action)?;
            if let Some(registered) = state.cleanups.get_mut(&ticket.id.0) {
                registered.consumed = true;
            }
            sum_cost(&mut state.cleanup_cost, &cost);
            if self.reject_cleanup_completion
                || cost.cleanup_bytes > ticket.allowance.bytes
                || cost.cleanup_calls > ticket.allowance.calls
            {
                return Err(TicketRefusal::FrozenFactsMismatch);
            }
            Ok(())
        })
    }

    fn settle_operation(
        &self,
        operation: OperationId,
        facts: SettlementFacts,
        remaining: Option<Box<dyn RetainedOwnership>>,
    ) -> Settlement {
        self.with(|state| state.settled.push(facts.clone()));
        Settlement {
            operation,
            facts,
            remaining,
        }
    }
}

// ---- scripted SFTP server and transport --------------------------------------

pub(super) fn frame(kind: u8, id: Option<u32>, body: &[u8]) -> Vec<u8> {
    let mut frame = vec![0, 0, 0, 0, kind];
    if let Some(id) = id {
        frame.extend_from_slice(&id.to_be_bytes());
    }
    frame.extend_from_slice(body);
    let length = (frame.len() - 4) as u32;
    frame[0..4].copy_from_slice(&length.to_be_bytes());
    frame
}

pub(super) fn status(id: u32, code: u32) -> Vec<u8> {
    let mut body = code.to_be_bytes().to_vec();
    body.extend_from_slice(&[0; 8]);
    frame(wire::FXP_STATUS, Some(id), &body)
}

pub(super) fn handle(id: u32, raw: &[u8]) -> Vec<u8> {
    let mut body = (raw.len() as u32).to_be_bytes().to_vec();
    body.extend_from_slice(raw);
    frame(wire::FXP_HANDLE, Some(id), &body)
}

pub(super) fn names(id: u32, entries: &[&[u8]]) -> Vec<u8> {
    let mut body = (entries.len() as u32).to_be_bytes().to_vec();
    for name in entries {
        body.extend_from_slice(&(name.len() as u32).to_be_bytes());
        body.extend_from_slice(name);
        body.extend_from_slice(&0u32.to_be_bytes());
        body.extend_from_slice(
            &(wire::ATTR_SIZE | wire::ATTR_PERMISSIONS | wire::ATTR_ACMODTIME).to_be_bytes(),
        );
        body.extend_from_slice(&7u64.to_be_bytes());
        body.extend_from_slice(&(wire::S_IFREG | 0o644).to_be_bytes());
        body.extend_from_slice(&1_700_000_000u32.to_be_bytes());
        body.extend_from_slice(&1_700_000_001u32.to_be_bytes());
    }
    frame(wire::FXP_NAME, Some(id), &body)
}

pub(super) fn attrs(id: u32, mode: u32) -> Vec<u8> {
    let mut body = wire::ATTR_PERMISSIONS.to_be_bytes().to_vec();
    body.extend_from_slice(&mode.to_be_bytes());
    frame(wire::FXP_ATTRS, Some(id), &body)
}

#[derive(Clone, Debug)]
pub(super) struct Request {
    pub kind: u8,
    pub id: u32,
    pub argument: Vec<u8>,
    /// The request's fields after its first string (OPEN's flags and
    /// attributes, READ's offset and length).
    pub rest: Vec<u8>,
}

/// The pseudo-request a script receives when its server has been idle for
/// `MemTransport::idle_flush` with no request: a chance to send replies it
/// held back (out-of-order delivery without a deadlock).
pub(super) const IDLE_REQUEST: u8 = 0;

pub(super) type Script = Box<dyn FnMut(&Request, &mut Vec<Request>) -> Vec<Vec<u8>> + Send>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum ChannelEvent {
    Request(u8),
    Eof,
    Close,
}

pub(super) type ChannelLog = Arc<Mutex<Vec<ChannelEvent>>>;

/// One emulated connection's network counters and input bound, shared by its
/// pipe and connection. Input past the bound ends the connection without
/// being read, as a killed `TrackedStream` does.
pub(super) struct MemWire {
    pub bytes_in: AtomicU64,
    pub bytes_out: AtomicU64,
    pub input_limit: AtomicU64,
    /// Highest input bound granted before cleanup.
    pub max_limit: AtomicU64,
    /// Both-way bound on `bytes_in + bytes_out` (cleanup).
    pub traffic_limit: AtomicU64,
    pub exhausted: AtomicBool,
    pub killed: AtomicBool,
    /// Paused by the Driver (cleanup between tickets).
    pub paused: AtomicBool,
    /// Bytes the Driver moved while it had paused the wire: a real paused
    /// stream would not move them, so every test expects zero.
    pub moved_while_paused: AtomicU64,
    /// The server started a key re-exchange, which the Driver refuses (R4):
    /// the session ended as a Protocol fault.
    pub rekeyed: AtomicBool,
}

impl MemWire {
    fn new(handshake: u64, input_limit: u64) -> Self {
        Self {
            bytes_in: AtomicU64::new(handshake),
            bytes_out: AtomicU64::new(0),
            input_limit: AtomicU64::new(input_limit),
            max_limit: AtomicU64::new(input_limit),
            traffic_limit: AtomicU64::new(u64::MAX),
            exhausted: AtomicBool::new(false),
            killed: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            moved_while_paused: AtomicU64::new(0),
            rekeyed: AtomicBool::new(false),
        }
    }

    /// The server starts a re-exchange: as the russh connection refusing it,
    /// the session ends at once and reports a Protocol fault.
    pub(super) fn rekey(&self) {
        self.rekeyed.store(true, Ordering::SeqCst);
        self.killed.store(true, Ordering::SeqCst);
    }

    fn set_limit(&self, limit: u64) {
        self.input_limit.store(limit, Ordering::SeqCst);
        if limit != u64::MAX {
            self.max_limit.fetch_max(limit, Ordering::SeqCst);
        }
    }

    fn killed(&self) -> bool {
        self.killed.load(Ordering::SeqCst)
    }

    fn traffic(&self) -> u64 {
        self.bytes_in.load(Ordering::SeqCst) + self.bytes_out.load(Ordering::SeqCst)
    }

    /// Whether `length` more bytes fit both bounds (`read` for input);
    /// otherwise the wire ends, as a killed stream does, moving nothing.
    fn admit(&self, length: u64, read: bool) -> bool {
        if self.paused.load(Ordering::SeqCst) {
            self.moved_while_paused.fetch_add(length, Ordering::SeqCst);
        }
        let input = !read
            || self.bytes_in.load(Ordering::SeqCst) + length
                <= self.input_limit.load(Ordering::SeqCst);
        if input && self.traffic() + length <= self.traffic_limit.load(Ordering::SeqCst) {
            return true;
        }
        self.exhausted.store(true, Ordering::SeqCst);
        self.killed.store(true, Ordering::SeqCst);
        false
    }

    fn sent(&self, length: u64) {
        self.bytes_out.fetch_add(length, Ordering::SeqCst);
    }
}

/// Bytes the emulated handshake reads, and one control message (channel
/// EOF/CLOSE, DISCONNECT) costs on the emulated wire.
const MEM_HANDSHAKE_BYTES: u64 = 512;
const MEM_CONTROL_BYTES: u64 = 32;

pub(crate) struct MemPipe {
    to_server: mpsc::UnboundedSender<Vec<u8>>,
    from_server: mpsc::UnboundedReceiver<PipeEvent>,
    log: ChannelLog,
    eof_reply: Option<mpsc::UnboundedSender<PipeEvent>>,
    wire: Arc<MemWire>,
    gate: Option<Arc<SendGate>>,
}

/// Holds the first request frame of one kind inside `Pipe::send` until the
/// test releases it: a send that is under way when a stop arrives.
pub(super) struct SendGate {
    kind: u8,
    armed: AtomicBool,
    reached: AtomicBool,
    notify: tokio::sync::Notify,
    release: tokio::sync::Semaphore,
}

impl SendGate {
    pub(super) fn new(kind: u8) -> Arc<Self> {
        Arc::new(Self {
            kind,
            armed: AtomicBool::new(true),
            reached: AtomicBool::new(false),
            notify: tokio::sync::Notify::new(),
            release: tokio::sync::Semaphore::new(0),
        })
    }

    /// Returns once the held send has begun.
    pub(super) async fn reached(&self) {
        loop {
            let notified = self.notify.notified();
            let mut notified = std::pin::pin!(notified);
            notified.as_mut().enable();
            if self.reached.load(Ordering::SeqCst) {
                return;
            }
            notified.await;
        }
    }

    /// Lets the held send complete.
    pub(super) fn release(&self) {
        self.release.add_permits(1);
    }

    async fn pass(&self, kind: u8) {
        if kind == self.kind && self.armed.swap(false, Ordering::SeqCst) {
            self.reached.store(true, Ordering::SeqCst);
            self.notify.notify_waiters();
            if let Ok(permit) = self.release.acquire().await {
                permit.forget();
            }
        }
    }
}

impl Pipe for MemPipe {
    async fn send(&mut self, frame: &[u8]) -> Result<(), PipeError> {
        if let Some(gate) = &self.gate {
            gate.pass(frame[4]).await;
        }
        if self.wire.killed() || !self.wire.admit(frame.len() as u64, false) {
            return Err(PipeError);
        }
        self.log
            .lock()
            .unwrap()
            .push(ChannelEvent::Request(frame[4]));
        self.wire.sent(frame.len() as u64);
        self.to_server.send(frame.to_vec()).map_err(|_| PipeError)
    }

    async fn recv(&mut self) -> PipeEvent {
        if self.wire.killed() {
            return PipeEvent::Closed;
        }
        let event = self.from_server.recv().await.unwrap_or(PipeEvent::Closed);
        if self.wire.killed() {
            // The session ended meanwhile (a refused rekey).
            return PipeEvent::Closed;
        }
        let length = match &event {
            PipeEvent::Data(data) => data.len() as u64,
            PipeEvent::Stderr(length) => *length as u64,
            _ => 0,
        };
        if !self.wire.admit(length, true) {
            return PipeEvent::Closed;
        }
        self.wire.bytes_in.fetch_add(length, Ordering::SeqCst);
        event
    }

    async fn send_eof(&mut self) -> Result<(), PipeError> {
        if self.wire.killed() || !self.wire.admit(MEM_CONTROL_BYTES, false) {
            return Err(PipeError);
        }
        self.log.lock().unwrap().push(ChannelEvent::Eof);
        self.wire.sent(MEM_CONTROL_BYTES);
        // OpenSSH's sftp-server exits on stdin EOF and sshd closes the channel.
        if let Some(reply) = self.eof_reply.take() {
            let _ = reply.send(PipeEvent::Closed);
        }
        Ok(())
    }

    async fn send_close(&mut self) -> Result<(), PipeError> {
        if self.wire.killed() || !self.wire.admit(MEM_CONTROL_BYTES, false) {
            return Err(PipeError);
        }
        self.log.lock().unwrap().push(ChannelEvent::Close);
        self.wire.sent(MEM_CONTROL_BYTES);
        Ok(())
    }
}

/// Stderr the scripted server writes before answering the first request of
/// one kind: `(request kind, bytes)`.
pub(super) type StderrFlood = Option<(u8, u64)>;

/// How a scripted server's VERSION and idle behavior look: extension
/// pairs it advertises, the idle time after which it calls its script with
/// an `IDLE_REQUEST`, stderr it writes once before the first replies it
/// releases when idle, and a gate on the client's sends.
#[derive(Clone, Default)]
pub(super) struct ServeOptions {
    pub version_extensions: Vec<(Vec<u8>, Vec<u8>)>,
    pub idle_flush: Option<Duration>,
    pub idle_stderr: Option<u64>,
    pub send_gate: Option<Arc<SendGate>>,
}

fn version_payload(extensions: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
    let mut payload = 3u32.to_be_bytes().to_vec();
    for (name, data) in extensions {
        payload.extend_from_slice(&(name.len() as u32).to_be_bytes());
        payload.extend_from_slice(name);
        payload.extend_from_slice(&(data.len() as u32).to_be_bytes());
        payload.extend_from_slice(data);
    }
    payload
}

fn serve(
    mut script: Script,
    log: ChannelLog,
    wire: Arc<MemWire>,
    silent_close: bool,
    mut flood: StderrFlood,
    options: ServeOptions,
) -> MemPipe {
    let (to_server, mut server_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let (server_tx, from_server) = mpsc::unbounded_channel::<PipeEvent>();
    let eof_reply = (!silent_close).then(|| server_tx.clone());
    let gate = options.send_gate.clone();
    tokio::spawn(async move {
        let mut held = Vec::new();
        let mut idle_stderr = options.idle_stderr;
        loop {
            let request = match options.idle_flush {
                Some(idle) => match tokio::time::timeout(idle, server_rx.recv()).await {
                    Ok(request) => request,
                    Err(_) => {
                        let idle = Request {
                            kind: IDLE_REQUEST,
                            id: 0,
                            argument: Vec::new(),
                            rest: Vec::new(),
                        };
                        let replies = script(&idle, &mut held);
                        if !replies.is_empty()
                            && let Some(stderr) = idle_stderr.take()
                            && server_tx.send(PipeEvent::Stderr(stderr as usize)).is_err()
                        {
                            return;
                        }
                        for reply in replies {
                            if server_tx.send(PipeEvent::Data(reply)).is_err() {
                                return;
                            }
                        }
                        continue;
                    }
                },
                None => server_rx.recv().await,
            };
            let Some(request) = request else {
                return;
            };
            let kind = request[4];
            if let Some((on, total)) = flood
                && kind == on
            {
                flood = None;
                let mut sent = 0;
                while sent < total {
                    let chunk = (total - sent).min(32 * 1024);
                    if server_tx.send(PipeEvent::Stderr(chunk as usize)).is_err() {
                        return;
                    }
                    sent += chunk;
                }
            }
            let replies = if kind == wire::FXP_INIT {
                vec![frame(
                    wire::FXP_VERSION,
                    None,
                    &version_payload(&options.version_extensions),
                )]
            } else {
                let id = u32::from_be_bytes(request[5..9].try_into().unwrap());
                let length = u32::from_be_bytes(request[9..13].try_into().unwrap()) as usize;
                let request = Request {
                    kind,
                    id,
                    argument: request[13..13 + length].to_vec(),
                    rest: request[13 + length..].to_vec(),
                };
                script(&request, &mut held)
            };
            for reply in replies {
                if server_tx.send(PipeEvent::Data(reply)).is_err() {
                    return;
                }
            }
        }
    });
    MemPipe {
        to_server,
        from_server,
        log,
        eof_reply,
        wire,
        gate,
    }
}

/// A transport whose "handshake" applies the real trust decision to a
/// fixed server key and whose channel is the scripted server.
pub(super) struct MemTransport {
    pub host_key: ObservedHostKey,
    pub script: Mutex<Option<Script>>,
    pub connects: AtomicUsize,
    pub refuse_authentication: bool,
    pub silent_close: bool,
    /// Keep the "session task" alive after close until the test releases it.
    pub hold_exit: bool,
    pub stderr_flood: StderrFlood,
    /// Fail after authentication with this failure, leaving a session task
    /// and a key decryption running (their guards go to `SharedMem::pending`
    /// in that order) as an interrupted authentication does.
    pub fail_with_pending: Option<BrowserFailure>,
    pub log: ChannelLog,
    pub serve: ServeOptions,
}

impl MemTransport {
    pub(super) fn new(script: Script) -> Self {
        Self {
            host_key: ObservedHostKey {
                algorithm: "ssh-ed25519".into(),
                sha256: [7; 32],
                fingerprint: "SHA256:fixture".into(),
                certificate: false,
            },
            script: Mutex::new(Some(script)),
            connects: AtomicUsize::new(0),
            refuse_authentication: false,
            silent_close: false,
            hold_exit: false,
            stderr_flood: None,
            fail_with_pending: None,
            log: ChannelLog::default(),
            serve: ServeOptions::default(),
        }
    }

    pub(super) fn pin(&self) -> HostKeyPin {
        HostKeyPin::confirm(&self.host_key)
    }

    pub(super) fn channel_log(&self) -> Vec<ChannelEvent> {
        self.log.lock().unwrap().clone()
    }
}

pub(crate) struct MemConnection {
    transport: Arc<MemTransportShared>,
    observed: ObservedHostKey,
    watch: ExitWatch,
    guard: Option<ExitGuard>,
    wire: Arc<MemWire>,
}

/// The parts of a MemTransport a connection reaches after connect.
pub(super) struct MemTransportShared {
    script: Mutex<Option<Script>>,
    log: ChannelLog,
    silent_close: bool,
    hold_exit: bool,
    stderr_flood: StderrFlood,
    held: Arc<Mutex<Vec<ExitGuard>>>,
    closed_gracefully: Arc<AtomicBool>,
    serve: ServeOptions,
}

/// `SftpTransport` for an `Arc<MemTransport>` so a test keeps handles: the
/// transport, held session exits, whether close was graceful (DISCONNECT),
/// every connection's wire and the guards of work left by a failed connect.
pub(super) struct SharedMem {
    pub transport: Arc<MemTransport>,
    pub held: Arc<Mutex<Vec<ExitGuard>>>,
    pub graceful: Arc<AtomicBool>,
    pub wires: Arc<Mutex<Vec<Arc<MemWire>>>>,
    pub pending: Arc<Mutex<Vec<ExitGuard>>>,
}

impl SharedMem {
    pub(super) fn new(transport: MemTransport) -> Self {
        Self {
            transport: Arc::new(transport),
            held: Arc::default(),
            graceful: Arc::default(),
            wires: Arc::default(),
            pending: Arc::default(),
        }
    }
}

impl SftpTransport for SharedMem {
    type Connection = MemConnection;

    async fn connect(&self, request: ConnectRequest<'_>) -> Result<MemConnection, ConnectFailure> {
        let transport = &self.transport;
        transport.connects.fetch_add(1, Ordering::SeqCst);
        let observed = transport.host_key.clone();
        let decision = trust::decide(request.grant.pin.as_ref(), &observed);
        if !decision.accepts() {
            return Err(ConnectFailure {
                failure: BrowserFailure {
                    qualification_reason: None,
                    omissions: Default::default(),
                    code: BrowserErrorCode::TrustChanged,
                    limiting_axis: None,
                },
                host_key: Some((observed, decision)),
                authentication_attempted: false,
                source_bytes: 128,
                pending: Vec::new(),
            });
        }
        if transport.refuse_authentication {
            return Err(ConnectFailure {
                failure: BrowserFailure {
                    qualification_reason: None,
                    omissions: Default::default(),
                    code: BrowserErrorCode::Unauthorized,
                    limiting_axis: None,
                },
                host_key: Some((observed, decision)),
                authentication_attempted: true,
                source_bytes: 256,
                pending: Vec::new(),
            });
        }
        if let Some(failure) = &transport.fail_with_pending {
            let (session, session_guard) = exit_pair(LiveResources {
                sockets: 1,
                tasks: 1,
                ..LiveResources::default()
            });
            let (decode, decode_guard) = exit_pair(LiveResources {
                bytes: 64,
                tasks: 1,
                ..LiveResources::default()
            });
            self.pending
                .lock()
                .unwrap()
                .extend([session_guard, decode_guard]);
            return Err(ConnectFailure {
                failure: failure.clone(),
                host_key: Some((observed, decision)),
                authentication_attempted: true,
                source_bytes: 256,
                pending: vec![session, decode],
            });
        }
        let (watch, guard) = exit_pair(LiveResources {
            sockets: 1,
            tasks: 1,
            ..LiveResources::default()
        });
        let wire = Arc::new(MemWire::new(MEM_HANDSHAKE_BYTES, request.input_limit));
        self.wires.lock().unwrap().push(Arc::clone(&wire));
        let script = transport.script.lock().unwrap().take();
        Ok(MemConnection {
            transport: Arc::new(MemTransportShared {
                script: Mutex::new(script),
                log: Arc::clone(&transport.log),
                silent_close: transport.silent_close,
                hold_exit: transport.hold_exit,
                stderr_flood: transport.stderr_flood,
                held: Arc::clone(&self.held),
                closed_gracefully: Arc::clone(&self.graceful),
                serve: transport.serve.clone(),
            }),
            observed,
            watch,
            guard: Some(guard),
            wire,
        })
    }
}

impl SftpConnection for MemConnection {
    type Pipe = MemPipe;

    fn observed_host_key(&self) -> Option<&ObservedHostKey> {
        Some(&self.observed)
    }

    async fn open_sftp(&mut self, _deadline: Instant) -> Result<MemPipe, BrowserFailure> {
        let script = self
            .transport
            .script
            .lock()
            .unwrap()
            .take()
            .ok_or(BrowserFailure {
                qualification_reason: None,
                omissions: Default::default(),
                code: BrowserErrorCode::Protocol,
                limiting_axis: None,
            })?;
        Ok(serve(
            script,
            Arc::clone(&self.transport.log),
            Arc::clone(&self.wire),
            self.transport.silent_close,
            self.transport.stderr_flood,
            self.transport.serve.clone(),
        ))
    }

    fn source_bytes(&self) -> u64 {
        self.wire.bytes_in.load(Ordering::SeqCst)
    }

    fn sent_bytes(&self) -> u64 {
        self.wire.bytes_out.load(Ordering::SeqCst)
    }

    fn set_input_limit(&self, limit: u64) {
        self.wire.set_limit(limit);
    }

    fn set_traffic_limit(&self, limit: u64) {
        self.wire.traffic_limit.store(limit, Ordering::SeqCst);
    }

    fn pause(&self) -> Traffic {
        self.wire.paused.store(true, Ordering::SeqCst);
        Traffic {
            sent: self.wire.bytes_out.load(Ordering::SeqCst),
            received: self.wire.bytes_in.load(Ordering::SeqCst),
        }
    }

    fn resume(&self) {
        self.wire.paused.store(false, Ordering::SeqCst);
    }

    fn fault(&self) -> Option<BrowserFailure> {
        if self.wire.rekeyed.load(Ordering::SeqCst) {
            return Some(BrowserFailure {
                qualification_reason: None,
                omissions: Default::default(),
                code: BrowserErrorCode::Protocol,
                limiting_axis: None,
            });
        }
        self.wire
            .exhausted
            .load(Ordering::SeqCst)
            .then_some(BrowserFailure {
                qualification_reason: None,
                omissions: Default::default(),
                code: BrowserErrorCode::Protocol,
                limiting_axis: Some(BrowserLimitReason::ProtocolInput),
            })
    }

    fn live(&self) -> LiveResources {
        self.watch.live()
    }

    async fn close(mut self, disconnect: Option<Instant>) -> Closed {
        // Every in-memory test: nothing moved while no cleanup ticket was
        // live (a real paused stream would not have moved it).
        assert_eq!(
            self.wire.moved_while_paused.load(Ordering::SeqCst),
            0,
            "the Driver moved traffic while the connection was paused"
        );
        // As the russh connection: DISCONNECT only before its deadline, and
        // only within the wire's bounds.
        let sent = disconnect.is_some_and(|by| Instant::now() < by)
            && !self.wire.killed()
            && self.wire.admit(MEM_CONTROL_BYTES, false);
        if sent {
            self.wire.sent(MEM_CONTROL_BYTES);
        }
        self.transport
            .closed_gracefully
            .store(sent, Ordering::SeqCst);
        self.wire.killed.store(true, Ordering::SeqCst);
        let guard = self.guard.take();
        let unexited = if self.transport.hold_exit {
            self.transport.held.lock().unwrap().extend(guard);
            Some(self.watch.clone())
        } else {
            drop(guard);
            None
        };
        Closed {
            unexited,
            bytes_in: self.wire.bytes_in.load(Ordering::SeqCst),
            bytes_out: self.wire.bytes_out.load(Ordering::SeqCst),
        }
    }
}

// ---- multi-connection scripted server (WP10b application tests) -------------

/// One scripted server reached by many finite operations (WP10b): each
/// connection applies the real trust decision to the server's current key
/// (`rotate`/`present_certificate` change it), counts the logins that would
/// reach authentication, and serves the directory map as it is then. While
/// `unreachable` is set a connection fails as an unreachable endpoint does.
/// Directory path → (name, mode) entries.
type ScriptedDirectories = HashMap<Vec<u8>, Vec<(Vec<u8>, u32)>>;

pub(crate) struct ScriptedServer {
    key: Mutex<ObservedHostKey>,
    directories: Mutex<ScriptedDirectories>,
    pub(crate) connects: AtomicUsize,
    pub(crate) authentications: AtomicUsize,
    pub(crate) unreachable: AtomicBool,
    pub(crate) requests: Mutex<Vec<(u8, Vec<u8>)>>,
    log: ChannelLog,
    held: Arc<Mutex<Vec<ExitGuard>>>,
    graceful: Arc<AtomicBool>,
    capture_file: Mutex<Option<Script>>,
}

fn observed_key(seed: u8, certificate: bool) -> ObservedHostKey {
    ObservedHostKey {
        algorithm: "ssh-ed25519".into(),
        sha256: [seed; 32],
        fingerprint: russh::keys::ssh_key::Fingerprint::Sha256([seed; 32]).to_string(),
        certificate,
    }
}

impl ScriptedServer {
    pub(crate) fn new(seed: u8) -> Arc<Self> {
        Arc::new(Self {
            key: Mutex::new(observed_key(seed, false)),
            directories: Mutex::default(),
            connects: AtomicUsize::new(0),
            authentications: AtomicUsize::new(0),
            unreachable: AtomicBool::new(false),
            requests: Mutex::default(),
            log: ChannelLog::default(),
            held: Arc::default(),
            graceful: Arc::default(),
            capture_file: Mutex::new(None),
        })
    }

    pub(crate) fn key(&self) -> ObservedHostKey {
        self.key.lock().unwrap().clone()
    }

    pub(crate) fn set_capture_file(&self, bytes: &[u8]) {
        *self.capture_file.lock().unwrap() = Some(super::capture_tests::host_file_script(bytes));
    }

    /// The server's host key is replaced (reinstall, or an interceptor).
    pub(crate) fn rotate(&self, seed: u8) {
        *self.key.lock().unwrap() = observed_key(seed, false);
    }

    pub(crate) fn present_certificate(&self, seed: u8) {
        *self.key.lock().unwrap() = observed_key(seed, true);
    }

    /// Names (with a permissions mode) of one absolute directory path.
    pub(crate) fn set_directory(&self, path: &[u8], entries: &[(&[u8], u32)]) {
        self.directories.lock().unwrap().insert(
            path.to_vec(),
            entries
                .iter()
                .map(|(name, mode)| (name.to_vec(), *mode))
                .collect(),
        );
    }

    fn script(self: &Arc<Self>) -> Script {
        let server = Arc::clone(self);
        let mut handles: HashMap<Vec<u8>, (Vec<u8>, bool)> = HashMap::new();
        let mut next = 0u32;
        Box::new(move |request, _| {
            server
                .requests
                .lock()
                .unwrap()
                .push((request.kind, request.argument.clone()));
            let directories = server.directories.lock().unwrap();
            if (matches!(
                request.kind,
                wire::FXP_OPEN | wire::FXP_READ | wire::FXP_FSTAT
            ) || request.kind == wire::FXP_LSTAT && request.argument == b"/data/a.parquet"
                || request.kind == wire::FXP_CLOSE && !handles.contains_key(&request.argument))
                && let Some(script) = server.capture_file.lock().unwrap().as_mut()
            {
                return script(request, &mut Vec::new());
            }
            match request.kind {
                wire::FXP_OPENDIR => match directories.get(&request.argument) {
                    Some(_) => {
                        next += 1;
                        let raw = next.to_be_bytes().to_vec();
                        handles.insert(raw.clone(), (request.argument.clone(), false));
                        vec![handle(request.id, &raw)]
                    }
                    None => vec![status(request.id, wire::FX_NO_SUCH_FILE)],
                },
                wire::FXP_READDIR => match handles.get_mut(&request.argument) {
                    Some((path, served)) if !*served => {
                        *served = true;
                        let entries = directories.get(path).cloned().unwrap_or_default();
                        vec![typed_names(request.id, &entries)]
                    }
                    Some(_) => vec![status(request.id, wire::FX_EOF)],
                    None => vec![status(request.id, wire::FX_FAILURE)],
                },
                wire::FXP_CLOSE => {
                    handles.remove(&request.argument);
                    vec![status(request.id, wire::FX_OK)]
                }
                wire::FXP_LSTAT => {
                    let path = &request.argument;
                    if directories.contains_key(path) {
                        return vec![attrs(request.id, wire::S_IFDIR | 0o755)];
                    }
                    let split = path.iter().rposition(|byte| *byte == b'/');
                    let found = split.and_then(|at| {
                        let parent: &[u8] = if at == 0 { b"/" } else { &path[..at] };
                        directories.get(parent).and_then(|entries| {
                            entries
                                .iter()
                                .find(|(name, _)| name.as_slice() == &path[at + 1..])
                                .map(|(_, mode)| *mode)
                        })
                    });
                    match found {
                        Some(mode) => vec![attrs(request.id, mode)],
                        None => vec![status(request.id, wire::FX_NO_SUCH_FILE)],
                    }
                }
                _ => vec![status(request.id, wire::FX_OP_UNSUPPORTED)],
            }
        })
    }
}

fn typed_names(id: u32, entries: &[(Vec<u8>, u32)]) -> Vec<u8> {
    let mut body = (entries.len() as u32).to_be_bytes().to_vec();
    for (name, mode) in entries {
        body.extend_from_slice(&(name.len() as u32).to_be_bytes());
        body.extend_from_slice(name);
        body.extend_from_slice(&0u32.to_be_bytes());
        body.extend_from_slice(
            &(wire::ATTR_SIZE | wire::ATTR_PERMISSIONS | wire::ATTR_ACMODTIME).to_be_bytes(),
        );
        body.extend_from_slice(&7u64.to_be_bytes());
        body.extend_from_slice(&mode.to_be_bytes());
        body.extend_from_slice(&1_700_000_000u32.to_be_bytes());
        body.extend_from_slice(&1_700_000_001u32.to_be_bytes());
    }
    frame(wire::FXP_NAME, Some(id), &body)
}

/// `SftpTransport` over a shared [`ScriptedServer`].
pub(crate) struct ScriptedTransport(pub(crate) Arc<ScriptedServer>);

impl SftpTransport for ScriptedTransport {
    type Connection = MemConnection;

    async fn connect(&self, request: ConnectRequest<'_>) -> Result<MemConnection, ConnectFailure> {
        let server = &self.0;
        server.connects.fetch_add(1, Ordering::SeqCst);
        let refused = |code, host_key, authentication_attempted| ConnectFailure {
            failure: BrowserFailure {
                qualification_reason: None,
                omissions: Default::default(),
                code,
                limiting_axis: None,
            },
            host_key,
            authentication_attempted,
            source_bytes: 128,
            pending: Vec::new(),
        };
        if server.unreachable.load(Ordering::SeqCst) {
            return Err(refused(BrowserErrorCode::EndpointUnavailable, None, false));
        }
        let observed = server.key();
        let decision = trust::decide(request.grant.pin.as_ref(), &observed);
        if !decision.accepts() {
            return Err(refused(
                BrowserErrorCode::TrustChanged,
                Some((observed, decision)),
                false,
            ));
        }
        server.authentications.fetch_add(1, Ordering::SeqCst);
        let (watch, guard) = exit_pair(LiveResources {
            sockets: 1,
            tasks: 1,
            ..LiveResources::default()
        });
        Ok(MemConnection {
            transport: Arc::new(MemTransportShared {
                script: Mutex::new(Some(server.script())),
                log: Arc::clone(&server.log),
                silent_close: false,
                hold_exit: false,
                stderr_flood: None,
                held: Arc::clone(&server.held),
                closed_gracefully: Arc::clone(&server.graceful),
                serve: ServeOptions::default(),
            }),
            observed,
            watch,
            guard: Some(guard),
            wire: Arc::new(MemWire::new(MEM_HANDSHAKE_BYTES, request.input_limit)),
        })
    }
}

// ---- fixtures ------------------------------------------------------------------

/// Vault stand-in: hands out a fresh zeroizing copy of its secret per
/// acquisition, as the vault would for each finite operation.
pub(super) struct Source {
    pub secret: SftpSecret,
    pub pin: Option<HostKeyPin>,
    pub reports: Mutex<Vec<(ObservedHostKey, HostKeyDecision)>>,
}

impl Source {
    pub(super) fn password(pin: Option<HostKeyPin>) -> Self {
        Self::with(
            SftpSecret::Password(Zeroizing::new("fixture-password".into())),
            pin,
        )
    }

    pub(super) fn with(secret: SftpSecret, pin: Option<HostKeyPin>) -> Self {
        Self {
            secret,
            pin,
            reports: Mutex::default(),
        }
    }
}

pub(super) fn copy_secret(secret: &SftpSecret) -> SftpSecret {
    match secret {
        SftpSecret::Password(password) => SftpSecret::Password(password.clone()),
        SftpSecret::PrivateKey {
            openssh,
            passphrase,
        } => SftpSecret::PrivateKey {
            openssh: openssh.clone(),
            passphrase: passphrase.clone(),
        },
    }
}

impl SftpBindingSource for Source {
    async fn acquire(&self, _binding: &BindingRevision) -> Result<SftpMaterial, BrowserFailure> {
        let secret = copy_secret(&self.secret);
        Ok(SftpMaterial {
            endpoint: SftpEndpoint {
                host: "127.0.0.1".into(),
                port: 22,
            },
            username: "browse".into(),
            secret,
            host_key: self.pin.clone(),
        })
    }

    fn report_host_key(
        &self,
        _binding: &BindingRevision,
        observed: &ObservedHostKey,
        decision: HostKeyDecision,
    ) {
        self.reports
            .lock()
            .unwrap()
            .push((observed.clone(), decision));
    }
}

pub(super) fn directory(locator: &[u8]) -> DirectoryBinding {
    DirectoryBinding {
        expected_identity: None,
        owner: NativeOwner {
            window: OwnerId(1),
            document: OwnerDocumentEpoch(1),
        },
        root: BrowserRootId("sftp-root".into()),
        mount_epoch: MountAuthorityEpoch(1),
        directory_epoch: DirectoryBindingEpoch::after(0).unwrap(),
        locator: locator.to_vec(),
    }
}

pub(super) fn slice_limits() -> SliceLimits {
    SliceLimits {
        connect: Duration::from_secs(5),
        handshake_input_bytes: 8 * 1024 * 1024,
        logical_requests: 10_000,
        physical_attempts: 10_000,
        batches: 10_000,
        entries: 1_000_000,
        source_bytes: 512 * 1024 * 1024,
        retained_bytes: 64 * 1024 * 1024,
        wall: Duration::from_secs(30),
    }
}

pub(super) fn request(
    id: u64,
    locator: &[u8],
    scope: NativeScope,
    limits: SliceLimits,
) -> PreparationRequest {
    PreparationRequest {
        native_retry_origin: PreparationRetryOrigin::None,
        id: OperationId(id),
        owner: directory(locator).owner,
        pass: PassId(1),
        binding: Some(binding()),
        directory: directory(locator),
        scope,
        query: BrowserQuery {
            sort: BrowserSort::SourceOrder,
            name_filter: None,
        },
        purpose: OperationPurpose::InitialEnumeration,
        limits,
        cleanup: CleanupLimits {
            calls: 8,
            bytes: 64 * 1024,
            tasks: 1,
            grace: Duration::from_secs(5),
        },
        capability_epoch: CapabilityEpoch(1),
        policy_epoch: PolicyEpoch(1),
        completion_rule: SFTP_COMPLETION_RULE,
        acquisition: BrowserLeaseAcquisition::NoCredential,
        scheduling_class: BrowserInterest::VisibleDirectory,
        reservation_deadline: Tick(u64::MAX / 4),
    }
}

pub(super) fn demand() -> BatchDemand {
    BatchDemand {
        entries: 100,
        retained_bytes: 1024 * 1024,
        backpressure_budget: Duration::from_millis(u64::MAX / 4),
    }
}

type TestDriver = SftpDriver<Source, SharedMem>;

/// Driver, its transport, a registering authority and the held exits.
type Fixture = (
    Arc<TestDriver>,
    Arc<MemTransport>,
    Arc<TestAuthority>,
    Arc<Mutex<Vec<ExitGuard>>>,
);

pub(super) fn test_driver(
    source: Source,
    transport: MemTransport,
    protocol: ProtocolLimits,
) -> Fixture {
    driver_with(source, transport, protocol, 2)
}

fn driver_with(
    source: Source,
    transport: MemTransport,
    protocol: ProtocolLimits,
    connections: u32,
) -> Fixture {
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let shared = SharedMem::new(transport);
    let handle = Arc::clone(&shared.transport);
    let held = Arc::clone(&shared.held);
    let mut config = SftpDriverConfig::prototype(binding(), CapabilityEpoch(1));
    config.protocol = protocol;
    config.connections = connections;
    let driver = SftpDriver::new(config, source, shared, Arc::clone(&clock)).unwrap();
    (
        Arc::new(driver),
        handle,
        Arc::new(TestAuthority::new(clock)),
        held,
    )
}

pub(super) async fn begin_listing(
    driver: &TestDriver,
    authority: &Arc<TestAuthority>,
    locator: &[u8],
    limits: SliceLimits,
) -> SftpOperation<Source, SharedMem> {
    let stop = driver.new_stop_handle(OperationId(1));
    let prepared = driver
        .prepare(
            request(1, locator, NativeScope::Directory, limits),
            stop.clone(),
        )
        .await
        .unwrap();
    driver
        .begin(
            prepared.into_operation().unwrap(),
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            Arc::clone(authority) as Arc<dyn OperationAuthority>,
        )
        .ok()
        .unwrap()
}

/// Drive `next` to a terminal step, collecting every delivered raw name.
pub(super) async fn drain(
    operation: &mut SftpOperation<Source, SharedMem>,
    demand: BatchDemand,
) -> (Vec<Vec<u8>>, DriverStep) {
    let mut seen = Vec::new();
    loop {
        match operation.next(demand).await {
            DriverStep::Batch(batch) => {
                assert_eq!(batch.basis, CompletenessBasis::ServerReported);
                assert_eq!(batch.scope, NativeScope::Directory);
                seen.extend(
                    batch
                        .entries
                        .iter()
                        .map(|entry| entry.key.name.bytes().to_vec()),
                );
            }
            terminal => return (seen, terminal),
        }
    }
}

fn readdir_script(batches: Vec<Vec<&'static [u8]>>) -> Script {
    let mut remaining = batches.into_iter();
    Box::new(move |request, _| match request.kind {
        wire::FXP_OPENDIR => vec![handle(request.id, b"\x00\x00\x00\x00")],
        wire::FXP_READDIR => match remaining.next() {
            Some(batch) => vec![names(request.id, &batch)],
            None => vec![status(request.id, wire::FX_EOF)],
        },
        wire::FXP_CLOSE => vec![status(request.id, wire::FX_OK)],
        _ => vec![status(request.id, wire::FX_FAILURE)],
    })
}

fn kinds(log: &[ChannelEvent]) -> Vec<u8> {
    log.iter()
        .filter_map(|event| match event {
            ChannelEvent::Request(kind) => Some(*kind),
            _ => None,
        })
        .collect()
}

/// Dispatched requests the server saw: everything but INIT (part of the
/// Authenticate dispatch) and the cleanup CLOSE.
fn dispatched(log: &[ChannelEvent]) -> u64 {
    kinds(log)
        .iter()
        .filter(|kind| **kind != wire::FXP_INIT && **kind != wire::FXP_CLOSE)
        .count() as u64
}

/// P0-4: the settlement and the authority charge exactly the requests sent
/// (and the one Authenticate dispatch), each once whether answered on time,
/// late or never, with read-ahead for every read-ahead READDIR sent; late
/// and cleanup costs appear once, in the dispatch or ticket that paid them.
fn assert_exact_costs(
    settlement: &Settlement,
    authority: &TestAuthority,
    log: &[ChannelEvent],
    stats: &operation::OperationStats,
) {
    let cost = settlement.facts.cost;
    let sent = dispatched(log) + 1;
    assert_eq!(
        (cost.logical_requests, cost.physical_attempts),
        (sent, sent),
        "every request sent, once"
    );
    assert_eq!(cost.read_ahead, stats.read_ahead_requests);
    let debited = authority.request_cost();
    let cleanup = authority.cleanup_cost();
    assert_eq!(
        (
            debited.logical_requests,
            debited.physical_attempts,
            debited.read_ahead
        ),
        (
            cost.logical_requests,
            cost.physical_attempts,
            cost.read_ahead
        ),
        "the authority debited the same requests"
    );
    assert_eq!(
        cleanup.late_bytes, 0,
        "cleanup does not re-charge dispatched reply bytes"
    );
    assert_eq!(cost.late_bytes, debited.late_bytes);
    assert_eq!(cost.cleanup_calls, cleanup.cleanup_calls);
    assert_eq!(cost.cleanup_bytes, cleanup.cleanup_bytes);
}

// ---- tests -----------------------------------------------------------------------

#[tokio::test]
async fn an_eof_overtaking_an_earlier_readdir_is_not_completion() {
    // READDIR #1 is held; READDIR #2 is answered EOF first, then #1 gets
    // names (B06). Read-ahead 2 issues both before either reply.
    let mut readdirs = 0;
    let script: Script = Box::new(move |request, held| match request.kind {
        wire::FXP_OPENDIR => vec![handle(request.id, b"\x00\x00\x00\x07")],
        wire::FXP_READDIR => {
            readdirs += 1;
            match readdirs {
                1 => {
                    held.push(request.clone());
                    Vec::new()
                }
                2 => {
                    let first = held.pop().unwrap();
                    vec![
                        status(request.id, wire::FX_EOF),
                        names(first.id, &[b"a", b"b", b"c"]),
                    ]
                }
                _ => vec![status(request.id, wire::FX_EOF)],
            }
        }
        wire::FXP_CLOSE => vec![status(request.id, wire::FX_OK)],
        _ => vec![status(request.id, wire::FX_FAILURE)],
    });
    let protocol = ProtocolLimits {
        readahead: 2,
        ..ProtocolLimits::PROTOTYPE
    };
    let transport = MemTransport::new(script);
    let pin = transport.pin();
    let (driver, transport, authority, _) =
        test_driver(Source::password(Some(pin)), transport, protocol);
    let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
    let stats = operation.stats();
    let (seen, terminal) = drain(&mut operation, demand()).await;
    assert_eq!(seen, vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]);
    let DriverStep::End(end) = terminal else {
        panic!("expected End");
    };
    assert!(end.all_dispatched_results_processed);
    assert_eq!(end.signal, CompletionSignal::EofAndAllPriorReplies);
    assert_eq!(
        end.completed_basis(),
        Some(CompletenessBasis::ServerReported)
    );
    assert_eq!(stats.lock().unwrap().eof_before_earlier_reply, 1);
    let settlement = operation.finish(FinishReason::End).await.settlement;
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
    assert_eq!(settlement.facts.live, LiveResources::default());
    assert!(settlement.remaining.is_none());
    // CLOSE follows every READDIR reply; then the channel is retired EOF-first.
    let log = transport.channel_log();
    assert_eq!(*kinds(&log).last().unwrap(), wire::FXP_CLOSE);
    assert_eq!(log.last(), Some(&ChannelEvent::Eof));
    assert_eq!(
        authority.outstanding_dispatches(),
        0,
        "every ticket completed once"
    );
    assert_eq!(authority.invalid(), 0);
}

#[tokio::test]
async fn backpressure_failure_preserves_cumulative_omissions() {
    let transport = MemTransport::new(readdir_script(vec![vec![b"bad/name", b"a"]]));
    let pin = transport.pin();
    let (driver, _, authority, _) = test_driver(
        Source::password(Some(pin)),
        transport,
        ProtocolLimits::PROTOTYPE,
    );
    let mut op = begin_listing(&driver, &authority, b"/", slice_limits()).await;
    let demand = BatchDemand {
        backpressure_budget: Duration::from_millis(1),
        ..demand()
    };
    let DriverStep::Batch(batch) = op.next(demand).await else {
        panic!("batch")
    };
    assert_eq!(batch.omissions.unrepresentable, 1);
    drop(batch);
    tokio::time::sleep(Duration::from_millis(5)).await;
    let DriverStep::Failed(failure) = op.next(demand).await else {
        panic!("backpressure")
    };
    assert_eq!(
        failure.limiting_axis,
        Some(BrowserLimitReason::Backpressure)
    );
    assert_eq!(failure.omissions.unrepresentable, 1);
    assert_eq!(
        op.finish(FinishReason::Failed(failure))
            .await
            .settlement
            .facts
            .omissions
            .unrepresentable,
        1
    );
}

#[tokio::test]
async fn proposed_v1_prepares_and_delivers_an_sftp_window() {
    let resolved = crate::workspace_browser::policy::Policy::resolve(&BrowserPolicy::proposed_v1(
        PolicyEpoch(1),
    ))
    .unwrap();
    let transport = MemTransport::new(readdir_script(vec![vec![b"a"]]));
    let pin = transport.pin();
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let config = SftpDriverConfig::from_policy(binding(), CapabilityEpoch(1), &resolved).unwrap();
    assert!(config.protocol.max_packet as usize <= resolved.protocol.packet_bytes);
    assert!(config.max_depth <= resolved.locators.depth);
    let driver = SftpDriver::new(
        config,
        Source::password(Some(pin)),
        SharedMem::new(transport),
        clock.clone(),
    )
    .unwrap();
    let (limits, cleanup) = resolved.source_limits(EndpointKind::Sftp);
    let mut requested = request(1, b"/", NativeScope::Directory, limits);
    requested.cleanup = cleanup;
    let stop = driver.new_stop_handle(requested.id);
    let prepared = driver.prepare(requested, stop.clone()).await.unwrap();
    let mut op = driver
        .begin(
            prepared.into_operation().unwrap(),
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            Arc::new(TestAuthority::new(clock)),
        )
        .ok()
        .unwrap();
    let DriverStep::Batch(batch) = op
        .next(BatchDemand {
            entries: resolved.projection.native_batch.count,
            retained_bytes: resolved.projection.native_batch.bytes,
            backpressure_budget: resolved.calibration.stream_backpressure,
        })
        .await
    else {
        panic!("SFTP window")
    };
    assert_eq!(batch.entries[0].key.name.bytes(), b"a");
    op.finish(FinishReason::End).await;
}

#[tokio::test]
async fn filtered_name_pages_complete_their_original_tickets_before_end() {
    let script = readdir_script(vec![vec![b"."], vec![b".."], vec![b"a"]]);
    let transport = MemTransport::new(script);
    let pin = transport.pin();
    let (driver, _, authority, _) = test_driver(
        Source::password(Some(pin)),
        transport,
        ProtocolLimits {
            readahead: 1,
            ..ProtocolLimits::PROTOTYPE
        },
    );
    let mut operation = begin_listing(&driver, &authority, b"/", slice_limits()).await;
    let (seen, terminal) = drain(&mut operation, demand()).await;
    assert_eq!(seen, vec![b"a".to_vec()]);
    let DriverStep::End(end) = terminal else {
        panic!("expected End")
    };
    assert!(end.all_dispatched_results_processed);
    assert_eq!(authority.outstanding_dispatches(), 0);
    operation.finish(FinishReason::End).await;
}

#[tokio::test]
async fn a_normal_end_is_server_reported_and_unrepresentable_names_degrade_it() {
    let long = vec![b'n'; 2000];
    let long: &'static [u8] = Box::leak(long.into_boxed_slice());
    let script = readdir_script(vec![
        vec![b".", b"..", b"plain", b"caf\xe9"],
        vec![b"slash/inside", b"nul\x00inside", long, b"\xff"],
    ]);
    let transport = MemTransport::new(script);
    let pin = transport.pin();
    let (driver, _, authority, _) = test_driver(
        Source::password(Some(pin)),
        transport,
        ProtocolLimits::PROTOTYPE,
    );
    let mut operation = begin_listing(&driver, &authority, b"/", slice_limits()).await;
    let stats = operation.stats();
    let (seen, terminal) = drain(&mut operation, demand()).await;
    assert_eq!(
        seen,
        vec![b"plain".to_vec(), b"caf\xe9".to_vec(), b"\xff".to_vec()]
    );
    let DriverStep::End(end) = terminal else {
        panic!("expected End");
    };
    assert_eq!(
        end.basis,
        CompletenessBasis::ServerReported,
        "never Qualified"
    );
    assert_eq!(end.omissions.unrepresentable, 3);
    assert_eq!(
        end.completed_basis(),
        Some(CompletenessBasis::KnownTruncated),
        "a known omission degrades the end"
    );
    let stats = stats.lock().unwrap().clone();
    assert_eq!(
        stats.dot_entries, 2,
        "dots are skipped, not counted as omissions"
    );
    operation.finish(FinishReason::End).await;
}

#[tokio::test]
async fn stop_collects_every_reply_then_closes_and_awaits_status() {
    // Every READDIR returns two names; the consumer stops after the first
    // batch with read-ahead still in flight (B12 design: settle in order).
    let script: Script = Box::new(move |request, _| match request.kind {
        wire::FXP_OPENDIR => vec![handle(request.id, b"H")],
        wire::FXP_READDIR => vec![names(request.id, &[b"x", b"y"])],
        wire::FXP_CLOSE => vec![status(request.id, wire::FX_OK)],
        _ => vec![status(request.id, wire::FX_FAILURE)],
    });
    let transport = MemTransport::new(script);
    let pin = transport.pin();
    let (driver, transport, authority, _) = test_driver(
        Source::password(Some(pin)),
        transport,
        ProtocolLimits::PROTOTYPE,
    );
    let mut operation = begin_listing(&driver, &authority, b"/big", slice_limits()).await;
    let stats = operation.stats();
    let DriverStep::Batch(first) = operation.next(demand()).await else {
        panic!("expected a batch");
    };
    assert_eq!(first.entries.len(), 2);
    operation.stop_handle().request_stop(StopReason::Cancelled);
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Stopped
    ));
    assert!(
        matches!(operation.next(demand()).await, DriverStep::Stopped),
        "terminal repeats"
    );
    let readdirs_at_stop = kinds(&transport.channel_log())
        .iter()
        .filter(|kind| **kind == wire::FXP_READDIR)
        .count();
    let settlement = operation
        .finish(FinishReason::Stopped(StopReason::Cancelled))
        .await
        .settlement;
    let log = kinds(&transport.channel_log());
    assert_eq!(
        log.iter()
            .filter(|kind| **kind == wire::FXP_READDIR)
            .count(),
        readdirs_at_stop,
        "nothing is issued after stop"
    );
    assert_eq!(
        *log.last().unwrap(),
        wire::FXP_CLOSE,
        "CLOSE only after every reply"
    );
    let stats = stats.lock().unwrap().clone();
    assert_eq!(stats.close_status, Some(wire::FX_OK));
    assert!(
        stats.stopped_with_inflight >= 1,
        "read-ahead was in flight at the stop"
    );
    assert_eq!(
        stats.late_replies, stats.stopped_with_inflight,
        "every reply in flight at the stop is collected"
    );
    assert!(
        settlement.facts.cost.late_bytes > 0,
        "late replies stay charged"
    );
    assert_eq!(
        settlement.facts.resources,
        ResourceSettlement::TransferredToObservation
    );
    assert_eq!(
        settlement.facts.enumeration, None,
        "a stopped pass has no end evidence"
    );
    assert_eq!(authority.outstanding_dispatches(), 0);
    assert_eq!(
        authority.cleanup_admitted(),
        vec![
            CleanupAction::ConsumeFinalControlReply,
            CleanupAction::CloseOwnedHandle,
            CleanupAction::CloseOwnedChannel
        ]
    );
    assert_exact_costs(&settlement, &authority, &transport.channel_log(), &stats);
    drop(first);
}

#[tokio::test]
async fn a_silent_server_bounds_close_and_retires_the_channel() {
    // The server never answers CLOSE and never closes the channel after
    // EOF (a stopped sftp-server): settlement is bounded by the settle and
    // retire waits, not by the Slice's much later cleanup deadline.
    let mut readdirs = 0;
    let script: Script = Box::new(move |request, _| match request.kind {
        wire::FXP_OPENDIR => vec![handle(request.id, b"H")],
        wire::FXP_READDIR => {
            readdirs += 1;
            if readdirs == 1 {
                vec![names(request.id, &[b"a"])]
            } else {
                vec![status(request.id, wire::FX_EOF)]
            }
        }
        wire::FXP_CLOSE => Vec::new(),
        _ => vec![status(request.id, wire::FX_FAILURE)],
    });
    let mut transport = MemTransport::new(script);
    transport.silent_close = true;
    let pin = transport.pin();
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let shared = SharedMem::new(transport);
    let transport = Arc::clone(&shared.transport);
    let mut config = SftpDriverConfig::prototype(binding(), CapabilityEpoch(1));
    config.transport.settle_wait = Duration::from_millis(100);
    config.transport.retire_wait = Duration::from_millis(100);
    let driver = SftpDriver::new(
        config,
        Source::password(Some(pin)),
        shared,
        Arc::clone(&clock),
    )
    .unwrap();
    let authority = Arc::new(TestAuthority::new(clock));
    let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
    let stats = operation.stats();
    let (seen, terminal) = drain(&mut operation, demand()).await;
    assert_eq!(seen, vec![b"a".to_vec()]);
    assert!(matches!(terminal, DriverStep::End(_)));
    let started = Instant::now();
    let settlement = operation.finish(FinishReason::End).await.settlement;
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "bounded by settle/retire waits, not the 35 s cleanup deadline"
    );
    let stats = stats.lock().unwrap().clone();
    assert!(stats.close_sent);
    assert_eq!(
        stats.close_status, None,
        "the silent CLOSE is abandoned, not awaited"
    );
    let retired = stats.retired.unwrap();
    assert!(retired.eof_sent && !retired.server_close_seen && retired.forced_close_sent);
    assert_eq!(retired.abandoned_requests, 1, "the unanswered CLOSE");
    let log = transport.channel_log();
    let eof = log
        .iter()
        .position(|event| *event == ChannelEvent::Eof)
        .unwrap();
    let close = log
        .iter()
        .position(|event| *event == ChannelEvent::Close)
        .unwrap();
    assert!(
        eof < close,
        "EOF first; CLOSE only after the server stayed silent (R1)"
    );
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
    assert_eq!(
        settlement.facts.cost.cleanup_calls, 4,
        "CLOSE, EOF, the forced CLOSE and DISCONNECT are charged"
    );
    assert_exact_costs(&settlement, &authority, &log, &stats);
}

#[tokio::test]
async fn exhausted_cleanup_sends_no_cleanup_traffic_and_keeps_costs() {
    let script = readdir_script(vec![vec![b"a"], vec![b"b"], vec![b"c"], vec![b"d"]]);
    let transport = MemTransport::new(script);
    let pin = transport.pin();
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let shared = SharedMem::new(transport);
    let transport = Arc::clone(&shared.transport);
    let graceful = Arc::clone(&shared.graceful);
    let driver = SftpDriver::new(
        SftpDriverConfig::prototype(binding(), CapabilityEpoch(1)),
        Source::password(Some(pin)),
        shared,
        Arc::clone(&clock),
    )
    .unwrap();
    let mut authority = TestAuthority::new(clock);
    authority.cleanup_allowance = Some(0);
    let authority = Arc::new(authority);
    let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
    let stats = operation.stats();
    let DriverStep::Batch(_) = operation.next(demand()).await else {
        panic!("expected a batch");
    };
    operation.stop_handle().request_stop(StopReason::Revoked);
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Stopped
    ));
    let settlement = operation
        .finish(FinishReason::Stopped(StopReason::Revoked))
        .await
        .settlement;
    let log = transport.channel_log();
    assert!(
        !kinds(&log).contains(&wire::FXP_CLOSE),
        "no CLOSE without a cleanup ticket"
    );
    assert!(!log.contains(&ChannelEvent::Eof) && !log.contains(&ChannelEvent::Close));
    assert!(
        !graceful.load(Ordering::SeqCst),
        "no DISCONNECT without a cleanup ticket"
    );
    let stats = stats.lock().unwrap().clone();
    assert_eq!(
        stats.cleanup_refused,
        vec![
            CleanupAction::ConsumeFinalControlReply,
            CleanupAction::CloseOwnedChannel
        ]
    );
    assert!(stats.stopped_with_inflight >= 1);
    assert_eq!(
        stats.abandoned_requests, stats.stopped_with_inflight,
        "every unanswered dispatch still completes once"
    );
    assert_eq!(authority.outstanding_dispatches(), 0);
    // Local retirement still ends the connection; work cost is not refunded:
    // the abandoned requests keep the fixed cost charged when they were sent.
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
    assert_eq!(settlement.facts.cost.authentications, 1);
    assert_eq!(settlement.facts.cost.cleanup_calls, 0);
    assert_exact_costs(&settlement, &authority, &log, &stats);
}

#[tokio::test]
async fn unexited_work_stays_paid_until_it_actually_exits() {
    let script = readdir_script(vec![vec![b"a"]]);
    let mut transport = MemTransport::new(script);
    transport.hold_exit = true;
    let pin = transport.pin();
    let (driver, _, authority, held) = driver_with(
        Source::password(Some(pin)),
        transport,
        ProtocolLimits::PROTOTYPE,
        1,
    );
    let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
    let (_, terminal) = drain(&mut operation, demand()).await;
    assert!(matches!(terminal, DriverStep::End(_)));
    let settlement = operation.finish(FinishReason::End).await.settlement;
    assert_eq!(settlement.facts.resources, ResourceSettlement::Quarantined);
    let remaining = settlement.remaining.expect("unexited work is retained");
    let live = remaining.live_resources();
    assert_eq!((live.sockets, live.tasks, live.permits), (1, 1, 1));
    // The connection permit stays paid: a second operation cannot reserve.
    let stop = driver.new_stop_handle(OperationId(2));
    let mut blocked = request(2, b"/d", NativeScope::Directory, slice_limits());
    blocked.reservation_deadline = Tick(driver.shared.clock.now().0 + 50);
    let refused = driver
        .prepare(blocked, stop)
        .await
        .err()
        .expect("no free connection");
    assert_eq!(
        refused.failure.limiting_axis,
        Some(BrowserLimitReason::ResourceCapacity)
    );
    // Actual exit releases everything, without any timer.
    held.lock().unwrap().clear();
    assert_eq!(remaining.live_resources(), LiveResources::default());
    let stop = driver.new_stop_handle(OperationId(3));
    assert!(
        driver
            .prepare(
                request(3, b"/d", NativeScope::Directory, slice_limits()),
                stop
            )
            .await
            .is_ok(),
        "the permit returned with the exit"
    );
}

#[tokio::test]
async fn a_refused_completion_publishes_nothing_from_that_reply() {
    let script = readdir_script(vec![vec![b"one"], vec![b"two"]]);
    let transport = MemTransport::new(script);
    let pin = transport.pin();
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let shared = SharedMem::new(transport);
    let protocol = ProtocolLimits {
        readahead: 1,
        ..ProtocolLimits::PROTOTYPE
    };
    let mut config = SftpDriverConfig::prototype(binding(), CapabilityEpoch(1));
    config.protocol = protocol;
    let driver = SftpDriver::new(
        config,
        Source::password(Some(pin)),
        shared,
        Arc::clone(&clock),
    )
    .unwrap();
    let mut authority = TestAuthority::new(clock);
    // Observed: connect, OPENDIR, first READDIR. Refused: everything after.
    authority.refuse_after = Some(3);
    let authority = Arc::new(authority);
    let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
    let (seen, terminal) = drain(&mut operation, demand()).await;
    assert_eq!(
        seen,
        vec![b"one".to_vec()],
        "the refused reply's entries are not published"
    );
    assert!(matches!(
        terminal,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::Revoked,
            ..
        })
    ));
    operation
        .finish(FinishReason::Failed(BrowserFailure {
            qualification_reason: None,
            omissions: Default::default(),
            code: BrowserErrorCode::Revoked,
            limiting_axis: None,
        }))
        .await;
    assert_eq!(authority.outstanding_dispatches(), 0);
}

#[tokio::test]
async fn host_keys_are_decided_before_authentication_and_reported() {
    for (pin, expected) in [
        (None, HostKeyDecision::FirstContact),
        (
            Some(HostKeyPin::new("ssh-ed25519", [9; 32]).unwrap()),
            HostKeyDecision::Changed,
        ),
    ] {
        let transport = MemTransport::new(readdir_script(Vec::new()));
        let (driver, transport, authority, _) =
            test_driver(Source::password(pin), transport, ProtocolLimits::PROTOTYPE);
        let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
        let terminal = operation.next(demand()).await;
        assert!(
            matches!(
                terminal,
                DriverStep::Failed(BrowserFailure {
                    code: BrowserErrorCode::TrustChanged,
                    ..
                })
            ),
            "{expected:?}"
        );
        assert_eq!(
            BrowserErrorCode::TrustChanged.recovery(),
            BrowserRecovery::AwaitTrustRepair
        );
        let reports = driver.shared.source.reports.lock().unwrap().clone();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].1, expected);
        assert_eq!(reports[0].0.fingerprint, "SHA256:fixture");
        assert!(transport.channel_log().is_empty(), "no channel was opened");
        let settlement = operation
            .finish(FinishReason::Failed(BrowserFailure {
                qualification_reason: None,
                omissions: Default::default(),
                code: BrowserErrorCode::TrustChanged,
                limiting_axis: None,
            }))
            .await
            .settlement;
        assert_eq!(
            settlement.facts.cost.authentications, 0,
            "no credential was offered"
        );
        assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
    }
}

#[tokio::test]
async fn rsa_user_keys_are_refused_at_prepare_before_any_connection() {
    let transport = MemTransport::new(readdir_script(Vec::new()));
    let pin = transport.pin();
    let source = Source::with(
        SftpSecret::PrivateKey {
            openssh: synthetic_rsa_key(),
            passphrase: None,
        },
        Some(pin),
    );
    let (driver, transport, _, _) = test_driver(source, transport, ProtocolLimits::PROTOTYPE);
    let stop = driver.new_stop_handle(OperationId(1));
    let failure = driver
        .prepare(
            request(1, b"/d", NativeScope::Directory, slice_limits()),
            stop,
        )
        .await
        .err()
        .expect("RSA is refused");
    assert_eq!(failure.failure.code, BrowserErrorCode::UnsupportedPath);
    assert!(failure.retained.is_none());
    assert_eq!(
        failure.cost,
        WorkCost::default(),
        "nothing was spent on a connection"
    );
    assert_eq!(transport.connects.load(Ordering::SeqCst), 0);
    // Ed25519 material for the same Binding passes and authenticates.
    let transport = MemTransport::new(readdir_script(vec![vec![b"k"]]));
    let pin = transport.pin();
    let source = Source::with(
        SftpSecret::PrivateKey {
            openssh: generated_key(russh::keys::Algorithm::Ed25519, Some("pass")),
            passphrase: Some(Zeroizing::new("pass".into())),
        },
        Some(pin),
    );
    let (driver, _, authority, _) = test_driver(source, transport, ProtocolLimits::PROTOTYPE);
    let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
    let (seen, _) = drain(&mut operation, demand()).await;
    assert_eq!(seen, vec![b"k".to_vec()]);
    operation.finish(FinishReason::End).await;
}

#[tokio::test]
async fn path_resolvable_probes_never_prove_absence() {
    let script: Script = Box::new(|request, _| match request.argument.as_slice() {
        b"/lookup/regular.txt" => vec![attrs(request.id, wire::S_IFREG | 0o644)],
        b"/lookup/missing" => vec![status(request.id, wire::FX_NO_SUCH_FILE)],
        b"/lookup/denied" => vec![status(request.id, wire::FX_PERMISSION_DENIED)],
        _ => vec![status(request.id, wire::FX_FAILURE)],
    });
    let transport = MemTransport::new(script);
    let pin = transport.pin();
    let (driver, _, authority, _) = test_driver(
        Source::password(Some(pin)),
        transport,
        ProtocolLimits::PROTOTYPE,
    );
    let probe = |name: &[u8]| NameBindingProbe {
        directory: directory(b"/lookup"),
        key: RawKey {
            name: RawName::new(name.to_vec(), 64).unwrap(),
            comparator: BrowserComparator::NoGlobalOrder,
            facet: BrowserFacet::Name,
        },
        kind: ProbeKind::PathResolvable,
        expected_observation: ObservationGeneration(1),
    };
    let batch = NameBindingProbeBatch::new(
        vec![probe(b"regular.txt"), probe(b"missing"), probe(b"denied")],
        ProbeLimits {
            per_operation: CountAndBytes {
                count: 8,
                bytes: 64 * 1024,
            },
        },
    )
    .unwrap();
    let stop = driver.new_stop_handle(OperationId(1));
    let prepared = driver
        .prepare(
            request(1, b"/lookup", batch.scope(), slice_limits()),
            stop.clone(),
        )
        .await
        .unwrap();
    let mut operation = driver
        .begin(
            prepared.into_operation().unwrap(),
            NamespaceWork::Probes(batch),
            stop,
            Arc::clone(&authority) as Arc<dyn OperationAuthority>,
        )
        .ok()
        .unwrap();
    let mut findings = Vec::new();
    loop {
        match operation.next(demand()).await {
            DriverStep::Probe { result, .. } => findings.push(result),
            DriverStep::ProbesFinished { completed } => {
                assert_eq!(completed, 3);
                break;
            }
            _ => panic!("unexpected step"),
        }
    }
    let names: Vec<&[u8]> = findings
        .iter()
        .map(|result| result.probe.key.name.bytes())
        .collect();
    assert_eq!(
        names,
        vec![&b"regular.txt"[..], b"missing", b"denied"],
        "probe order"
    );
    assert!(matches!(
        &findings[0].finding,
        ProbeFinding::PresentAt { entry, actual_name: None } if entry.kind == BrowserEntryKind::File
    ));
    assert_eq!(
        findings[1].finding,
        ProbeFinding::Indeterminate {
            failure: Some(BrowserFailure {
                qualification_reason: None,
                omissions: Default::default(),
                code: BrowserErrorCode::UnknownCause,
                limiting_axis: None
            })
        },
        "NO_SUCH_FILE is ambiguous (ENOENT/ENOTDIR/ELOOP), never absence"
    );
    assert!(matches!(
        &findings[2].finding,
        ProbeFinding::Indeterminate { failure: Some(failure) } if failure.code == BrowserErrorCode::PermissionDenied
    ));
    for result in &findings {
        let current = ObservationEvidence {
            interval: ObservationInterval {
                start: Tick(0),
                end: Tick(0),
            },
            ..result.evidence.clone()
        };
        assert!(
            !result.proves_name_absence(&current),
            "PathResolvable never withdraws a leaf (B22)"
        );
    }
    operation.finish(FinishReason::End).await;
    assert!(authority.intents().contains(&AccessAction::ProbeName));
}

#[tokio::test]
async fn a_consumer_past_its_backpressure_window_ends_the_pass() {
    let script = readdir_script(vec![vec![b"a"], vec![b"b"], vec![b"c"]]);
    let transport = MemTransport::new(script);
    let pin = transport.pin();
    let protocol = ProtocolLimits {
        readahead: 1,
        ..ProtocolLimits::PROTOTYPE
    };
    let (driver, _, authority, _) = test_driver(Source::password(Some(pin)), transport, protocol);
    let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
    let short = BatchDemand {
        backpressure_budget: Duration::from_millis(20),
        ..demand()
    };
    assert!(matches!(operation.next(short).await, DriverStep::Batch(_)));
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Failed(BrowserFailure {
            qualification_reason: _,
            omissions: _,
            code: BrowserErrorCode::Limit,
            limiting_axis: Some(BrowserLimitReason::Backpressure)
        })
    ));
    let settlement = operation
        .finish(FinishReason::Partial {
            reason: BrowserLimitReason::Backpressure,
            restart_required: true,
        })
        .await
        .settlement;
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
}

#[tokio::test]
async fn slice_entry_and_demand_bounds_cut_batches() {
    let script = readdir_script(vec![vec![b"a", b"b", b"c", b"d", b"e"]]);
    let transport = MemTransport::new(script);
    let pin = transport.pin();
    let (driver, _, authority, _) = test_driver(
        Source::password(Some(pin)),
        transport,
        ProtocolLimits::PROTOTYPE,
    );
    let limits = SliceLimits {
        entries: 3,
        ..slice_limits()
    };
    let mut operation = begin_listing(&driver, &authority, b"/d", limits).await;
    let two = BatchDemand {
        entries: 2,
        ..demand()
    };
    let DriverStep::Batch(first) = operation.next(two).await else {
        panic!("expected a batch");
    };
    let DriverStep::Batch(second) = operation.next(two).await else {
        panic!("expected a batch");
    };
    assert_eq!((first.entries.len(), second.entries.len()), (2, 1));
    assert_eq!(
        first.evidence, second.evidence,
        "cuts of one reply share its evidence"
    );
    assert!(matches!(
        operation.next(two).await,
        DriverStep::Failed(BrowserFailure {
            qualification_reason: _,
            omissions: _,
            code: BrowserErrorCode::Limit,
            limiting_axis: Some(BrowserLimitReason::Entries)
        })
    ));
    let retained = first.ownership.live_resources().bytes + second.ownership.live_resources().bytes;
    assert!(retained > 0, "delivered batches are paid until dropped");
    drop((first, second));
    operation
        .finish(FinishReason::Partial {
            reason: BrowserLimitReason::Entries,
            restart_required: true,
        })
        .await;
}

#[tokio::test]
async fn malformed_and_oversize_replies_fail_as_protocol_input() {
    for hostile in ["oversize", "count"] {
        let script: Script = Box::new(move |request, _| match request.kind {
            wire::FXP_OPENDIR => vec![handle(request.id, b"\xff\xfe\x80\x00")],
            wire::FXP_READDIR if hostile == "oversize" => {
                let mut header = 0x2000_0000u32.to_be_bytes().to_vec();
                header.push(wire::FXP_NAME);
                header.extend_from_slice(&request.id.to_be_bytes());
                vec![header]
            }
            wire::FXP_READDIR => {
                let mut body = 0xFFFF_FFF0u32.to_be_bytes().to_vec();
                body.extend_from_slice(&[0; 64]);
                vec![frame(wire::FXP_NAME, Some(request.id), &body)]
            }
            wire::FXP_CLOSE => vec![status(request.id, wire::FX_OK)],
            _ => vec![status(request.id, wire::FX_FAILURE)],
        });
        let transport = MemTransport::new(script);
        let pin = transport.pin();
        let (driver, _, authority, _) = test_driver(
            Source::password(Some(pin)),
            transport,
            ProtocolLimits::PROTOTYPE,
        );
        let mut operation = begin_listing(&driver, &authority, b"/x", slice_limits()).await;
        let (seen, terminal) = drain(&mut operation, demand()).await;
        assert!(seen.is_empty());
        assert!(
            matches!(
                &terminal,
                DriverStep::Failed(BrowserFailure {
                    qualification_reason: _,
                    omissions: _,
                    code: BrowserErrorCode::Protocol,
                    limiting_axis: Some(BrowserLimitReason::ProtocolInput)
                })
            ),
            "{hostile}"
        );
        let settlement = operation
            .finish(FinishReason::Failed(BrowserFailure {
                qualification_reason: None,
                omissions: Default::default(),
                code: BrowserErrorCode::Protocol,
                limiting_axis: None,
            }))
            .await
            .settlement;
        assert_eq!(
            settlement.facts.resources,
            ResourceSettlement::Released,
            "{hostile}"
        );
        assert_eq!(authority.outstanding_dispatches(), 0, "{hostile}");
    }
}

#[tokio::test]
async fn begin_refuses_continuations_foreign_work_and_releases_at_once() {
    let transport = MemTransport::new(readdir_script(Vec::new()));
    let pin = transport.pin();
    let (driver, _, authority, _) = driver_with(
        Source::password(Some(pin)),
        transport,
        ProtocolLimits::PROTOTYPE,
        1,
    );
    let stop = driver.new_stop_handle(OperationId(1));
    let prepared = driver
        .prepare(
            request(1, b"/d", NativeScope::Directory, slice_limits()),
            stop.clone(),
        )
        .await
        .unwrap();
    let start_after = RawKey {
        name: RawName::new(b"m".to_vec(), 8).unwrap(),
        comparator: BrowserComparator::NoGlobalOrder,
        facet: BrowserFacet::Name,
    };
    let refused = driver
        .begin(
            prepared.into_operation().unwrap(),
            NamespaceWork::Enumerate(EnumerationStart::StartAfter(start_after)),
            stop,
            Arc::clone(&authority) as Arc<dyn OperationAuthority>,
        )
        .err()
        .expect("StartAfter is refused (RestartOnly)");
    assert_eq!(refused.failure.code, BrowserErrorCode::UnsupportedPath);
    assert!(refused.retained.is_none());
    // The only connection permit was released synchronously by the refusal.
    let stop = driver.new_stop_handle(OperationId(2));
    assert!(
        driver
            .prepare(
                request(2, b"/d", NativeScope::Directory, slice_limits()),
                stop
            )
            .await
            .is_ok()
    );
    // Foreign Binding, KeyRange scope and malformed locators never reach a wait.
    for (mut foreign, code) in [
        (
            request(3, b"/d", NativeScope::Directory, slice_limits()),
            BrowserErrorCode::UnsupportedPath,
        ),
        (
            request(
                4,
                b"/d",
                NativeScope::KeyRange {
                    after: None,
                    through: None,
                },
                slice_limits(),
            ),
            BrowserErrorCode::UnsupportedPath,
        ),
        (
            request(5, b"relative", NativeScope::Directory, slice_limits()),
            BrowserErrorCode::UnsupportedPath,
        ),
        (
            request(6, b"/a/../b", NativeScope::Directory, slice_limits()),
            BrowserErrorCode::UnsupportedPath,
        ),
        (
            request(7, b"/d", NativeScope::Directory, slice_limits()),
            BrowserErrorCode::ContinuationInvalid,
        ),
        (
            // One connection may not outlive russh's own one-hour rekey (R4).
            request(
                8,
                b"/d",
                NativeScope::Directory,
                SliceLimits {
                    wall: Duration::from_secs(2 * 3600),
                    ..slice_limits()
                },
            ),
            BrowserErrorCode::Limit,
        ),
    ] {
        match foreign.id.0 {
            3 => {
                foreign.binding = Some(BindingRevision {
                    trust_epoch: 2,
                    ..binding()
                });
            }
            7 => foreign.capability_epoch = CapabilityEpoch(0),
            _ => {}
        }
        let stop = driver.new_stop_handle(foreign.id);
        let failure = driver.prepare(foreign, stop).await.err().expect("refused");
        assert_eq!(failure.failure.code, code);
    }
}

#[test]
fn source_traits_declare_sftp_v3_facts() {
    let transport = MemTransport::new(readdir_script(Vec::new()));
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let driver = SftpDriver::new(
        SftpDriverConfig::prototype(binding(), CapabilityEpoch(4)),
        Source::password(None),
        SharedMem::new(transport),
        clock,
    )
    .unwrap();
    let traits = driver.source_traits(&directory(b"/data")).unwrap();
    assert_eq!(traits.endpoint, EndpointKind::Sftp);
    assert_eq!(traits.epoch, CapabilityEpoch(4));
    assert_eq!(
        traits.enumeration.value,
        Some(EnumerationMode::ConnectionHandle)
    );
    assert_eq!(
        traits.comparator.value,
        Some(BrowserComparator::NoGlobalOrder)
    );
    assert_eq!(
        traits.continuation.value,
        Some(CrossOperationContinuation::RestartOnly)
    );
    assert_eq!(
        traits.completion.value,
        Some(CompletionSignal::EofAndAllPriorReplies)
    );
    assert_eq!(
        traits.probe.value,
        Some(ProbeSupport::Name(ProbeKind::PathResolvable))
    );
    assert_eq!(traits.identity.value, Some(CrossOperationIdentity::None));
    assert_eq!(traits.hints.value, Some(ChangeHints::None));
    assert_eq!(traits.completion_rule, SFTP_COMPLETION_RULE);
    assert_eq!(
        traits.probe.qualification.application,
        BrowserQualificationState::NotQualified,
        "not wired into the application"
    );
    assert!(driver.source_traits(&directory(b"no-slash")).is_err());
}

#[test]
fn read_ahead_must_fit_the_russh_channel_queue() {
    let mut config = SftpDriverConfig::prototype(binding(), CapabilityEpoch(1));
    assert!(config.validate().is_ok());
    assert!(config.protocol.inflight_reply_bytes() <= config.transport.channel_queue_bytes());
    config.protocol.readahead = 16;
    assert!(
        config.validate().is_err(),
        "16 × 256 KiB replies would overflow 100 × 32 KiB queued messages (R2/R3)"
    );
    config.protocol.readahead = 4;
    config.transport.channel_buffer_messages = 10;
    assert!(config.validate().is_err());
}

#[tokio::test]
async fn stop_wakes_waiters_registered_before_and_after() {
    let stop = SftpStop::new();
    let early = tokio::spawn({
        let stop = stop.clone();
        async move { stop.stopped().await }
    });
    tokio::task::yield_now().await;
    stop.request_stop(StopReason::Deadline);
    stop.request_stop(StopReason::Cancelled);
    tokio::time::timeout(Duration::from_secs(1), early)
        .await
        .unwrap()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), stop.stopped())
        .await
        .unwrap();
    assert_eq!(
        stop.reason(),
        Some(StopReason::Deadline),
        "the first reason wins"
    );
}

// ---- review regressions (P0-1 … P1-1) ---------------------------------------------

/// A driver over `transport` with short settle and retire waits, its
/// transport handles and an authority tuned by `tune`.
fn tuned(
    transport: MemTransport,
    protocol: ProtocolLimits,
    configure: impl FnOnce(&mut SftpDriverConfig),
    tune: impl FnOnce(&mut TestAuthority),
) -> (Arc<TestDriver>, SharedHandles, Arc<TestAuthority>) {
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let pin = transport.pin();
    let shared = SharedMem::new(transport);
    let handles = SharedHandles {
        transport: Arc::clone(&shared.transport),
        graceful: Arc::clone(&shared.graceful),
        wires: Arc::clone(&shared.wires),
        pending: Arc::clone(&shared.pending),
    };
    let mut config = SftpDriverConfig::prototype(binding(), CapabilityEpoch(1));
    config.protocol = protocol;
    config.transport.settle_wait = Duration::from_millis(100);
    config.transport.retire_wait = Duration::from_millis(100);
    configure(&mut config);
    let driver = SftpDriver::new(
        config,
        Source::password(Some(pin)),
        shared,
        Arc::clone(&clock),
    )
    .unwrap();
    let mut authority = TestAuthority::new(clock);
    tune(&mut authority);
    (Arc::new(driver), handles, Arc::new(authority))
}

struct SharedHandles {
    transport: Arc<MemTransport>,
    graceful: Arc<AtomicBool>,
    wires: Arc<Mutex<Vec<Arc<MemWire>>>>,
    pending: Arc<Mutex<Vec<ExitGuard>>>,
}

impl SharedHandles {
    fn wire(&self) -> Arc<MemWire> {
        Arc::clone(&self.wires.lock().unwrap()[0])
    }
}

fn stop_after(stop: SftpStop, wait: Duration) {
    tokio::spawn(async move {
        tokio::time::sleep(wait).await;
        stop.request_stop(StopReason::Cancelled);
    });
}

#[tokio::test]
async fn overtaking_replies_never_widen_the_read_ahead_window() {
    // P0-1: the server holds the first READDIR and answers every later one
    // at once. Read-ahead 2 under a retained bound of exactly two reply
    // reservations: an overtaking reply keeps its slot and its bytes count,
    // so exactly two READDIRs are sent and the Driver waits for the first,
    // instead of accumulating dozens of out-of-order replies.
    let mut readdirs = 0;
    let script: Script = Box::new(move |request, held| match request.kind {
        wire::FXP_OPENDIR => vec![handle(request.id, b"H")],
        wire::FXP_READDIR => {
            readdirs += 1;
            if readdirs == 1 {
                held.push(request.clone());
                Vec::new()
            } else {
                let name = [b'n'; 100];
                vec![names(request.id, &[&name[..]; 8])]
            }
        }
        wire::FXP_CLOSE => vec![status(request.id, wire::FX_OK)],
        _ => vec![status(request.id, wire::FX_FAILURE)],
    });
    let protocol = ProtocolLimits {
        max_packet: 4096,
        readahead: 2,
        ..ProtocolLimits::PROTOTYPE
    };
    let (driver, handles, authority) = tuned(MemTransport::new(script), protocol, |_| {}, |_| {});
    let retained = 2 * operation::reply_reservation(&protocol);
    let limits = SliceLimits {
        retained_bytes: retained,
        ..slice_limits()
    };
    let mut operation = begin_listing(&driver, &authority, b"/d", limits).await;
    let stats = operation.stats();
    stop_after(operation.stop_handle(), Duration::from_millis(200));
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Stopped
    ));
    let sent = kinds(&handles.transport.channel_log())
        .iter()
        .filter(|kind| **kind == wire::FXP_READDIR)
        .count();
    assert_eq!(sent, 2, "only the window's READDIRs are sent");
    {
        let stats = stats.lock().unwrap();
        assert_eq!(stats.max_window, 2);
        assert_eq!(stats.max_out_of_order, 1, "one overtaking reply, held");
        assert!(
            stats.max_held_bytes <= retained,
            "held and reserved bytes stay within the Slice: {} > {retained}",
            stats.max_held_bytes
        );
        assert_eq!(
            stats.delivered_entries, 0,
            "nothing is delivered out of order"
        );
    }
    let settlement = operation
        .finish(FinishReason::Stopped(StopReason::Cancelled))
        .await
        .settlement;
    let stats = stats.lock().unwrap().clone();
    assert_eq!(stats.abandoned_requests, 1, "the held READDIR");
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
    assert_eq!(authority.outstanding_dispatches(), 0);
    assert_exact_costs(
        &settlement,
        &authority,
        &handles.transport.channel_log(),
        &stats,
    );
}

#[tokio::test]
async fn a_full_reply_arriving_out_of_order_holds_no_more_than_its_reservation() {
    // Re-review 3 (P1): the first READDIR is held; every later one is
    // answered with a NAME frame of the largest accepted size (4,096-byte
    // packet), which overtakes it. Its reservation is what it holds once it
    // has arrived (owner and payload), so held plus reserved never passes
    // the retained bound: under 8,200 bytes (two raw frames but less than two
    // reservations) only one READDIR is in flight; under exactly two
    // reservations the full frame overtakes and still fits.
    let protocol = ProtocolLimits {
        max_packet: 4096,
        readahead: 2,
        ..ProtocolLimits::PROTOTYPE
    };
    let reservation = operation::reply_reservation(&protocol);
    for (retained, window) in [(8_200, 1), (2 * reservation, 2)] {
        let mut readdirs = 0;
        let script: Script = Box::new(move |request, held| match request.kind {
            wire::FXP_OPENDIR => vec![handle(request.id, b"H")],
            wire::FXP_READDIR => {
                readdirs += 1;
                if readdirs == 1 {
                    held.push(request.clone());
                    return Vec::new();
                }
                // One short name, a long name filling the packet, no attrs.
                let mut body = 1u32.to_be_bytes().to_vec();
                body.extend_from_slice(&1u32.to_be_bytes());
                body.push(b'x');
                body.extend_from_slice(&4074u32.to_be_bytes());
                body.extend_from_slice(&[b'l'; 4074]);
                body.extend_from_slice(&0u32.to_be_bytes());
                let full = frame(wire::FXP_NAME, Some(request.id), &body);
                assert_eq!(full.len(), 4100, "the largest accepted frame");
                vec![full]
            }
            wire::FXP_CLOSE => vec![status(request.id, wire::FX_OK)],
            _ => vec![status(request.id, wire::FX_FAILURE)],
        });
        let (driver, handles, authority) =
            tuned(MemTransport::new(script), protocol, |_| {}, |_| {});
        let limits = SliceLimits {
            retained_bytes: retained,
            ..slice_limits()
        };
        let mut operation = begin_listing(&driver, &authority, b"/d", limits).await;
        let stats = operation.stats();
        stop_after(operation.stop_handle(), Duration::from_millis(100));
        assert!(matches!(
            operation.next(demand()).await,
            DriverStep::Stopped
        ));
        {
            let stats = stats.lock().unwrap();
            assert!(
                stats.max_held_bytes <= retained,
                "{retained}: held and reserved {} bytes",
                stats.max_held_bytes
            );
            assert_eq!(stats.max_window, window, "{retained}");
            assert_eq!(stats.max_out_of_order as u64, window - 1, "{retained}");
        }
        let settlement = operation
            .finish(FinishReason::Stopped(StopReason::Cancelled))
            .await
            .settlement;
        assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
        assert_eq!(authority.outstanding_dispatches(), 0);
        let stats = stats.lock().unwrap().clone();
        assert_exact_costs(
            &settlement,
            &authority,
            &handles.transport.channel_log(),
            &stats,
        );
    }
}

#[tokio::test]
async fn input_past_the_granted_allowance_ends_the_connection() {
    // P0-3: while its READDIRs wait, the server writes 64 MiB of stderr. The
    // connection may read only the outstanding replies' reservations and the
    // control allowance; the flood ends it as ProtocolInput, never read on.
    let mut transport = MemTransport::new(readdir_script(vec![vec![b"a"]]));
    transport.stderr_flood = Some((wire::FXP_READDIR, 64 * 1024 * 1024));
    let (driver, handles, authority) = tuned(transport, ProtocolLimits::PROTOTYPE, |_| {}, |_| {});
    let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
    let (seen, terminal) = drain(&mut operation, demand()).await;
    assert!(seen.is_empty());
    assert!(matches!(
        terminal,
        DriverStep::Failed(BrowserFailure {
            qualification_reason: _,
            omissions: _,
            code: BrowserErrorCode::Protocol,
            limiting_axis: Some(BrowserLimitReason::ProtocolInput)
        })
    ));
    let wire = handles.wire();
    let read = wire.bytes_in.load(Ordering::SeqCst);
    assert!(wire.exhausted.load(Ordering::SeqCst));
    assert!(
        read <= wire.max_limit.load(Ordering::SeqCst),
        "never past a grant"
    );
    let protocol = ProtocolLimits::PROTOTYPE;
    let bound = operation::HANDSHAKE_INPUT_BYTES
        + u64::from(protocol.readahead) * operation::input_credit(&protocol)
        + operation::CONTROL_INPUT_BYTES;
    assert!(read <= bound, "{read} > {bound}");
    let stats = operation.stats();
    let sent = wire.bytes_out.load(Ordering::SeqCst);
    let settlement = operation
        .finish(FinishReason::Failed(BrowserFailure {
            qualification_reason: None,
            omissions: Default::default(),
            code: BrowserErrorCode::Protocol,
            limiting_axis: Some(BrowserLimitReason::ProtocolInput),
        }))
        .await
        .settlement;
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
    assert_eq!(authority.outstanding_dispatches(), 0);
    // The connection ended at its bound: finish moves no byte, sends no
    // cleanup message and asks no ticket for one.
    assert_eq!(
        (
            wire.bytes_in.load(Ordering::SeqCst),
            wire.bytes_out.load(Ordering::SeqCst)
        ),
        (read, sent)
    );
    let stats = stats.lock().unwrap().clone();
    assert!(!stats.close_sent && stats.retired.is_none() && !stats.disconnect_sent);
    assert!(
        !authority.cleanup_admitted().iter().any(|action| matches!(
            action,
            CleanupAction::ConsumeFinalControlReply
                | CleanupAction::CloseOwnedHandle
                | CleanupAction::CloseOwnedChannel
        )),
        "{:?}",
        authority.cleanup_admitted()
    );
    assert_eq!(settlement.facts.cost.cleanup_calls, 0);
    assert_eq!(
        settlement.facts.cost.source_bytes, read,
        "settled at the bytes actually read"
    );
}

#[tokio::test]
async fn work_left_by_an_interrupted_connect_stays_paid_until_every_exit() {
    // P0-2: an authentication cut off by stop or its deadline leaves the
    // session task and the key decryption running. Both, the decryption's
    // secret copies and the connection permit stay paid until the last of
    // them actually exits, in whatever order.
    let mut transport = MemTransport::new(readdir_script(Vec::new()));
    transport.fail_with_pending = Some(BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code: BrowserErrorCode::Cancelled,
        limiting_axis: None,
    });
    let (driver, handles, authority) = tuned(
        transport,
        ProtocolLimits::PROTOTYPE,
        |config| {
            config.connections = 1;
            config.transport.join_grace = Duration::from_millis(50);
        },
        |_| {},
    );
    let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::Cancelled,
            ..
        })
    ));
    let settlement = operation
        .finish(FinishReason::Failed(BrowserFailure {
            qualification_reason: None,
            omissions: Default::default(),
            code: BrowserErrorCode::Cancelled,
            limiting_axis: None,
        }))
        .await
        .settlement;
    assert_eq!(settlement.facts.resources, ResourceSettlement::Quarantined);
    assert!(
        authority
            .cleanup_admitted()
            .contains(&CleanupAction::JoinOwnedTask)
    );
    let remaining = settlement.remaining.expect("unexited work is retained");
    assert_eq!(
        remaining.live_resources(),
        LiveResources {
            bytes: 64,
            sockets: 1,
            tasks: 2,
            permits: 1,
            ..LiveResources::default()
        }
    );
    let blocked = |id: u64| {
        let driver = Arc::clone(&driver);
        async move {
            let stop = driver.new_stop_handle(OperationId(id));
            let mut request = request(id, b"/d", NativeScope::Directory, slice_limits());
            request.reservation_deadline = Tick(driver.shared.clock.now().0 + 50);
            driver.prepare(request, stop).await.is_err()
        }
    };
    assert!(blocked(2).await, "the permit is still paid");
    // The session task exits first: the decryption still holds the permit.
    let session = handles.pending.lock().unwrap().remove(0);
    drop(session);
    assert_eq!(
        remaining.live_resources(),
        LiveResources {
            bytes: 64,
            tasks: 1,
            permits: 1,
            ..LiveResources::default()
        }
    );
    assert!(blocked(3).await, "not released by the first exit");
    handles.pending.lock().unwrap().clear();
    assert_eq!(remaining.live_resources(), LiveResources::default());
    assert!(!blocked(4).await, "released by the last exit");
}

#[tokio::test]
async fn cleanup_waits_end_at_their_ticket_deadline() {
    // P1-1: a silent server (no STATUS for CLOSE, no CLOSE after EOF) under
    // the default 5 s settle and 2 s retire waits; each cleanup ticket ends
    // 10 ms after admission, and every wait ends with its ticket.
    let mut readdirs = 0;
    let script: Script = Box::new(move |request, _| match request.kind {
        wire::FXP_OPENDIR => vec![handle(request.id, b"H")],
        wire::FXP_READDIR => {
            readdirs += 1;
            if readdirs == 1 {
                vec![names(request.id, &[b"a"])]
            } else {
                vec![status(request.id, wire::FX_EOF)]
            }
        }
        wire::FXP_CLOSE => Vec::new(),
        _ => vec![status(request.id, wire::FX_FAILURE)],
    });
    let mut transport = MemTransport::new(script);
    transport.silent_close = true;
    let (driver, _, authority) = tuned(
        transport,
        ProtocolLimits::PROTOTYPE,
        |config| config.transport = TransportLimits::PROTOTYPE,
        |authority| authority.ticket_wait = Some(Duration::from_millis(10)),
    );
    let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
    let stats = operation.stats();
    let (_, terminal) = drain(&mut operation, demand()).await;
    assert!(matches!(terminal, DriverStep::End(_)));
    let started = Instant::now();
    let settlement = operation.finish(FinishReason::End).await.settlement;
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_millis(500),
        "bounded by the 10 ms tickets, not the 5 s + 2 s waits: {elapsed:?}"
    );
    let stats = stats.lock().unwrap().clone();
    assert!(stats.close_sent && stats.close_status.is_none());
    let retired = stats.retired.unwrap();
    assert!(retired.eof_sent && !retired.server_close_seen);
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
}

#[tokio::test]
async fn a_short_cleanup_allowance_retires_locally() {
    // P1-1: admitted tickets whose allowance cannot pay a message send none.
    // Without calls: no CLOSE, EOF, forced CLOSE or DISCONNECT. With bytes
    // below the late replies: the drain stops at the bytes (the connection
    // ends unread), the handle is not closed and nothing more is read.
    for case in ["no calls", "few bytes"] {
        let name = [b'm'; 600];
        let script: Script = Box::new(move |request, _| match request.kind {
            wire::FXP_OPENDIR => vec![handle(request.id, b"H")],
            wire::FXP_READDIR => vec![names(request.id, &[&name[..]; 4])],
            wire::FXP_CLOSE => vec![status(request.id, wire::FX_OK)],
            _ => vec![status(request.id, wire::FX_FAILURE)],
        });
        let (driver, handles, authority) = tuned(
            MemTransport::new(script),
            ProtocolLimits::PROTOTYPE,
            |_| {},
            |authority| {
                if case == "no calls" {
                    authority.ticket_allowance.calls = 0;
                } else {
                    authority.ticket_allowance.bytes = 1024;
                }
            },
        );
        let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
        let stats = operation.stats();
        let DriverStep::Batch(first) = operation.next(demand()).await else {
            panic!("{case}: expected a batch");
        };
        operation.stop_handle().request_stop(StopReason::Cancelled);
        assert!(matches!(
            operation.next(demand()).await,
            DriverStep::Stopped
        ));
        let read_at_stop = handles.wire().bytes_in.load(Ordering::SeqCst);
        let settlement = operation
            .finish(FinishReason::Stopped(StopReason::Cancelled))
            .await
            .settlement;
        let log = handles.transport.channel_log();
        let stats = stats.lock().unwrap().clone();
        assert!(stats.stopped_with_inflight >= 1, "{case}");
        if case == "no calls" {
            assert!(!kinds(&log).contains(&wire::FXP_CLOSE) && !stats.close_sent);
            assert_eq!(stats.late_replies, stats.stopped_with_inflight);
            assert!(!log.contains(&ChannelEvent::Eof) && !log.contains(&ChannelEvent::Close));
            assert!(!handles.graceful.load(Ordering::SeqCst), "no DISCONNECT");
            assert_eq!(
                stats.cleanup_short,
                vec![
                    CleanupAction::CloseOwnedHandle,
                    CleanupAction::CloseOwnedChannel
                ]
            );
            assert_eq!(settlement.facts.cost.cleanup_calls, 0);
        } else {
            assert_eq!(
                stats.late_replies, stats.stopped_with_inflight,
                "already dispatched replies spend their original input credits"
            );
            let read = handles.wire().bytes_in.load(Ordering::SeqCst) - read_at_stop;
            assert!(read > 1024, "reply bytes are not cleanup bytes");
            assert!(stats.close_sent);
            assert!(
                settlement.facts.cost.cleanup_bytes
                    <= authority.cleanup_admitted().len() as u64 * 1024
            );
        }
        assert_eq!(
            settlement.facts.resources,
            ResourceSettlement::TransferredToObservation,
            "{case}"
        );
        assert_eq!(authority.outstanding_dispatches(), 0, "{case}");
        assert_exact_costs(&settlement, &authority, &log, &stats);
        drop(first);
    }
}

#[tokio::test]
async fn a_decoded_reply_must_fit_the_retained_bytes_before_allocation() {
    // Re-review regression (P0): a reply within the 4,096-byte packet bound
    // that names 100 one-byte entries decodes to far more than its raw size.
    // Its decoded size is measured first and refused under the 8,200-byte
    // retained bound, before any entry is allocated.
    let mut seen = false;
    let script: Script = Box::new(move |request, _| match request.kind {
        wire::FXP_OPENDIR => vec![handle(request.id, b"H")],
        wire::FXP_READDIR if !seen => {
            seen = true;
            let frame = names(request.id, &[&b"x"[..]; 100]);
            assert!(frame.len() <= 4100);
            vec![frame]
        }
        wire::FXP_READDIR => vec![status(request.id, wire::FX_EOF)],
        wire::FXP_CLOSE => vec![status(request.id, wire::FX_OK)],
        _ => vec![status(request.id, wire::FX_FAILURE)],
    });
    let protocol = ProtocolLimits {
        max_packet: 4096,
        readahead: 1,
        ..ProtocolLimits::PROTOTYPE
    };
    let (driver, _, authority) = tuned(MemTransport::new(script), protocol, |_| {}, |_| {});
    let limits = SliceLimits {
        retained_bytes: 8_200,
        ..slice_limits()
    };
    let mut operation = begin_listing(&driver, &authority, b"/d", limits).await;
    let stats = operation.stats();
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Failed(BrowserFailure {
            qualification_reason: _,
            omissions: _,
            code: BrowserErrorCode::Limit,
            limiting_axis: Some(BrowserLimitReason::Bytes)
        })
    ));
    {
        let stats = stats.lock().unwrap();
        assert!(
            stats.max_held_bytes <= 8_200,
            "held {} before refusing",
            stats.max_held_bytes
        );
        assert_eq!(stats.decoded_entries, 0, "nothing was materialized");
    }
    let settlement = operation
        .finish(FinishReason::Partial {
            reason: BrowserLimitReason::Bytes,
            restart_required: true,
        })
        .await
        .settlement;
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
    assert_eq!(authority.outstanding_dispatches(), 0);
}

#[tokio::test]
async fn cleanup_never_sends_after_its_ticket_expires() {
    // Re-review regression (P1): each cleanup ticket is live when issued
    // and ends 10 ms later. The silent peer uses up the CLOSE's and then the
    // retirement's whole ticket: no forced CLOSE and no DISCONNECT follow
    // once the deadline has passed (`timeout_at` would still poll a ready
    // send); the connection ends locally.
    let mut readdirs = 0;
    let script: Script = Box::new(move |request, _| match request.kind {
        wire::FXP_OPENDIR => vec![handle(request.id, b"H")],
        wire::FXP_READDIR => {
            readdirs += 1;
            if readdirs == 1 {
                vec![names(request.id, &[b"a"])]
            } else {
                vec![status(request.id, wire::FX_EOF)]
            }
        }
        wire::FXP_CLOSE => Vec::new(),
        _ => vec![status(request.id, wire::FX_FAILURE)],
    });
    let mut transport = MemTransport::new(script);
    transport.silent_close = true;
    let (driver, handles, authority) = tuned(
        transport,
        ProtocolLimits::PROTOTYPE,
        |config| config.transport = TransportLimits::PROTOTYPE,
        |authority| authority.ticket_wait = Some(Duration::from_millis(10)),
    );
    let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
    let stats = operation.stats();
    let (_, terminal) = drain(&mut operation, demand()).await;
    assert!(matches!(terminal, DriverStep::End(_)));
    let settlement = operation.finish(FinishReason::End).await.settlement;
    let stats = stats.lock().unwrap().clone();
    let retired = stats.retired.unwrap();
    assert!(retired.eof_sent && !retired.server_close_seen);
    assert!(
        !retired.forced_close_sent
            && !handles
                .transport
                .channel_log()
                .contains(&ChannelEvent::Close),
        "no forced CLOSE after the deadline"
    );
    assert!(
        !handles.graceful.load(Ordering::SeqCst) && !stats.disconnect_sent,
        "no DISCONNECT after the deadline"
    );
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
}

#[tokio::test]
async fn an_incomplete_late_reply_spends_its_dispatch_not_cleanup_bytes() {
    let mut readdirs = 0;
    let script: Script = Box::new(move |request, _| match request.kind {
        wire::FXP_OPENDIR => vec![handle(request.id, b"H")],
        wire::FXP_READDIR => {
            readdirs += 1;
            if readdirs == 1 {
                vec![names(request.id, &[b"a"])]
            } else {
                let mut reply = names(request.id, &[&[b'n'; 2000]]);
                reply.truncate(1024);
                vec![reply]
            }
        }
        _ => Vec::new(),
    });
    let (driver, handles, authority) = tuned(
        MemTransport::new(script),
        ProtocolLimits {
            readahead: 2,
            ..ProtocolLimits::PROTOTYPE
        },
        |_| {},
        |authority| {
            authority.ticket_allowance.bytes = 64;
            authority.cleanup_allowance = Some(1);
        },
    );
    let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
    let DriverStep::Batch(first) = operation.next(demand()).await else {
        panic!("expected batch")
    };
    drop(first);
    operation.stop_handle().request_stop(StopReason::Cancelled);
    let settlement = operation
        .finish(FinishReason::Stopped(StopReason::Cancelled))
        .await
        .settlement;
    assert_eq!(authority.request_cost().late_bytes, 1024);
    assert_eq!(authority.cleanup_cost().cleanup_bytes, 0);
    assert_eq!(settlement.facts.cost.late_bytes, 1024);
    assert_eq!(authority.outstanding_dispatches(), 0);
    assert_eq!(
        authority.request_cost().source_bytes,
        handles.wire().bytes_in.load(Ordering::SeqCst)
    );
}

#[tokio::test]
async fn a_refused_cleanup_completion_stops_all_further_protocol_cleanup() {
    let (driver, handles, authority) = tuned(
        MemTransport::new(readdir_script(vec![vec![b"a"], vec![b"b"]])),
        ProtocolLimits {
            readahead: 2,
            ..ProtocolLimits::PROTOTYPE
        },
        |_| {},
        |authority| authority.reject_cleanup_completion = true,
    );
    let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
    let DriverStep::Batch(first) = operation.next(demand()).await else {
        panic!("expected batch")
    };
    drop(first);
    operation.stop_handle().request_stop(StopReason::Cancelled);
    let settlement = operation
        .finish(FinishReason::Stopped(StopReason::Cancelled))
        .await
        .settlement;
    assert!(!kinds(&handles.transport.channel_log()).contains(&wire::FXP_CLOSE));
    assert!(!handles.graceful.load(Ordering::SeqCst));
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
    assert_eq!(authority.outstanding_dispatches(), 0);
}

#[tokio::test]
async fn no_cleanup_ticket_means_no_cleanup_traffic_at_all() {
    // Without any ticket the connection may not move one more byte: a late
    // reply arriving after the stop ends it locally instead of being read.
    let script = readdir_script(vec![vec![b"a"], vec![b"b"], vec![b"c"], vec![b"d"]]);
    let (driver, handles, authority) = tuned(
        MemTransport::new(script),
        ProtocolLimits::PROTOTYPE,
        |_| {},
        |authority| authority.cleanup_allowance = Some(0),
    );
    let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
    let DriverStep::Batch(first) = operation.next(demand()).await else {
        panic!("expected a batch");
    };
    operation.stop_handle().request_stop(StopReason::Cancelled);
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Stopped
    ));
    let wire = handles.wire();
    let (read, sent) = (
        wire.bytes_in.load(Ordering::SeqCst),
        wire.bytes_out.load(Ordering::SeqCst),
    );
    let settlement = operation
        .finish(FinishReason::Stopped(StopReason::Cancelled))
        .await
        .settlement;
    assert_eq!(
        (
            wire.bytes_in.load(Ordering::SeqCst),
            wire.bytes_out.load(Ordering::SeqCst)
        ),
        (read, sent),
        "nothing read or written under a refused cleanup"
    );
    assert_eq!(settlement.facts.cost.cleanup_calls, 0);
    drop(first);
}

#[allow(dead_code)]
fn _exit_watch_is_send(watch: ExitWatch) -> impl Send {
    watch
}

#[tokio::test]
async fn a_full_out_of_order_frame_and_its_owner_fit_the_reservation() {
    let mut readdirs = 0;
    let script: Script = Box::new(move |request, held| match request.kind {
        wire::FXP_OPENDIR => vec![handle(request.id, b"H")],
        wire::FXP_READDIR => {
            readdirs += 1;
            if readdirs == 1 {
                held.push(request.clone());
                Vec::new()
            } else {
                // A valid NAME frame of exactly 4,096 bytes plus its prefix:
                // one short filename, ignored longname, empty attrs.
                let mut body = 1u32.to_be_bytes().to_vec();
                body.extend_from_slice(&1u32.to_be_bytes());
                body.push(b'x');
                body.extend_from_slice(&4074u32.to_be_bytes());
                body.extend_from_slice(&vec![b'l'; 4074]);
                body.extend_from_slice(&0u32.to_be_bytes());
                let full = frame(wire::FXP_NAME, Some(request.id), &body);
                assert_eq!(full.len(), 4100);
                vec![full]
            }
        }
        wire::FXP_CLOSE => vec![status(request.id, wire::FX_OK)],
        _ => vec![status(request.id, wire::FX_FAILURE)],
    });
    let protocol = ProtocolLimits {
        max_packet: 4096,
        readahead: 2,
        ..ProtocolLimits::PROTOTYPE
    };
    let (driver, _, authority) = tuned(MemTransport::new(script), protocol, |_| {}, |_| {});
    let mut operation = begin_listing(
        &driver,
        &authority,
        b"/d",
        SliceLimits {
            retained_bytes: 8200,
            ..slice_limits()
        },
    )
    .await;
    let stats = operation.stats();
    stop_after(operation.stop_handle(), Duration::from_millis(30));
    let _ = operation.next(demand()).await;
    let peak = stats.lock().unwrap().max_held_bytes;
    operation
        .finish(FinishReason::Stopped(StopReason::Cancelled))
        .await;
    eprintln!("retained limit8200, full out-of-order frame held/reserved peak={peak}");
    assert!(
        peak <= 8200,
        "a full raw reply plus its retained owner exceeds the reservation"
    );
}

#[tokio::test]
async fn cr1_one_readdir_reply_keeps_one_ticket_and_revoke_refuses_its_next_cut() {
    let transport = MemTransport::new(readdir_script(vec![vec![b"a", b"b", b"c"]]));
    let pin = transport.pin();
    let (driver, _, authority, _) = test_driver(
        Source::password(Some(pin)),
        transport,
        ProtocolLimits {
            readahead: 1,
            ..ProtocolLimits::PROTOTYPE
        },
    );
    let mut operation = begin_listing(&driver, &authority, b"/d", slice_limits()).await;
    let cut = BatchDemand {
        entries: 1,
        ..demand()
    };
    let first = operation.next(cut).await;
    assert!(matches!(&first, DriverStep::Batch(batch) if batch.entries.len() == 1));
    assert_eq!(
        authority.outstanding_dispatches(),
        1,
        "READDIR stays unconsumed across cuts"
    );
    let requests = authority.intents().len();
    authority.with(|state| state.deny_deliveries = true);
    let DriverStep::Failed(failure) = operation.next(cut).await else {
        panic!("revoked buffered cut");
    };
    assert_eq!(failure.code, BrowserErrorCode::Revoked);
    assert_eq!(
        authority.intents().len(),
        requests,
        "a cut is not another request"
    );
    drop(first);
    operation.finish(FinishReason::Failed(failure)).await;
    assert_eq!(
        authority.outstanding_dispatches(),
        0,
        "finish consumes the original request once"
    );
}
