//! One finite SFTP operation: connect, browse-channel protocol work, and
//! settlement. Owns its protocol state exclusively; the cloned stop handle
//! never borrows it. `next` stops issuing as soon as a stop is observed and
//! returns `Stopped`; `finish` then settles under cleanup tickets: collect
//! every dispatched reply, CLOSE the handle and await its STATUS, retire the
//! channel, disconnect, and join the operation's tasks.
//!
//! Each physical request carries its own DispatchTicket; a reply is
//! published only after `complete_request` returns Observed, with exactly
//! that dispatch's evidence (a batch never spans two READDIR replies).
//!
//! Bounds:
//! - Read-ahead is a window of request sequence numbers: a reply that
//!   overtakes an earlier one frees no slot until every earlier reply has
//!   been delivered. Out-of-order replies, decoded entries and delivered
//!   batches, at their allocated capacity, count against the Slice's
//!   retained bytes together with a full reply budget for every outstanding
//!   request.
//! - Input: the connection never reads past what is granted: the handshake
//!   allowance, then every outstanding request's reply reservation plus a
//!   control allowance (within the Slice's source bytes), then each cleanup
//!   ticket's bytes. More ends the connection as ProtocolInput.
//! - Cost: a request's fixed cost (logical request, physical attempt,
//!   read-ahead) is charged when it is sent; its reply, on time or late, adds
//!   only response bytes; an unanswered request completes with its fixed
//!   cost.
//! - Cleanup: each action runs under its ticket's allowance: until the
//!   earliest of the ticket's, the Slice's and the configured deadline, with
//!   the ticket's calls and bytes within what the Slice's cleanup allowance
//!   has left. Short of allowance, the channel and connection end locally;
//!   work that has not exited stays paid (Quarantined) until it does.

use std::collections::{BTreeMap, VecDeque};
use std::mem::size_of;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::time::{Instant, sleep_until, timeout_at};

use super::super::super::contract::{
    AccessAction, BatchDemand, BrowserFailure, CleanupAction, CleanupAllowance, CleanupTicket,
    CompletenessBasis, CompletionDecision, CompletionSignal, DirectoryObservation, DispatchTicket,
    DriverSettlement, DriverStep, EnumerationEndEvidence, FinishReason, LiveResources,
    NameBindingProbe, NameBindingProbeResult, NamespaceOperation, NativeBatch, NativeEntry,
    NativeScope, ObservationEvidence, ObservationInterval, OmissionCounts, OperationAuthority,
    OperationSlice, PageConsistency, PreparedOperation, ProbeFinding, ProjectionSettlement, RawKey,
    RawName, RequestIntent, RequestOutcome, ResourceSettlement, RetainedOwnership, SettlementFacts,
    Tick, WorkCost,
};
use super::super::super::wire::{
    BrowserComparator, BrowserEntryKind, BrowserErrorCode, BrowserFacet, BrowserLimitReason,
    BrowserModifiedTime, BrowserTimePrecision, MAX_BROWSER_RAW_NAME_BYTES,
};
use super::account::{
    BatchPayment, ExitWatch, OperationRemainder, RetainedBytes, park_until_all_exit,
};
use super::credential::SftpGrant;
use super::engine::{Engine, EngineError, EngineStats, HandleRef, Op, Reply, Retired};
use super::transport::{ConnectRequest, REKEY_SAFE_BYTES, SftpConnection, SftpTransport, Traffic};
use super::trust::HostKeyDecision;
use super::wire::{self, Attrs, ProtocolLimits};
use super::{
    BrowserClock, DriverShared, SftpBindingSource, SftpNoContinuation, SftpStop, instant_at, limit,
    refusal,
};

/// Input the whole establishment may read: version exchange, key exchange,
/// authentication, channel and subsystem setup and INIT/VERSION (the
/// Authenticate dispatch's reservation). OpenSSH 10.3p1 sends about 6 KiB;
/// russh accepts SSH_MSG_IGNORE at any time, so without a bound a server
/// could keep a connection reading until the connect budget.
pub(super) const HANDSHAKE_INPUT_BYTES: u64 = 64 * 1024;

/// Input allowed beyond the outstanding replies' reservations while the
/// browse channel is open: keepalive replies, window adjusts, the channel's
/// EOF/CLOSE and exit status, short stderr. Granted again at every protocol
/// event, never past the Slice's source bytes.
pub(super) const CONTROL_INPUT_BYTES: u64 = 64 * 1024;

/// A bound for one cleanup message on the wire (an SFTP CLOSE with a 256-byte
/// handle, or an SSH channel EOF/CLOSE or DISCONNECT, with framing, padding
/// and MAC). A message is sent only while this much of its ticket's bytes
/// remains; what was actually moved is measured and charged.
pub(super) const CLEANUP_MESSAGE_BYTES: u64 = 512;

/// Input reserved for one request's reply: the largest accepted reply plus
/// an eighth for SSH framing (CHANNEL_DATA headers, padding and MAC when the
/// server splits it into small packets).
pub(super) fn input_credit(protocol: &ProtocolLimits) -> u64 {
    let reply = u64::from(protocol.max_packet) + 4;
    reply + reply / 8
}

/// Retained bytes reserved for one request's reply: the most that reply can
/// hold once it has arrived, measured as an arrived reply is held (its
/// `Arrived` owner and a payload no larger than the largest accepted frame).
/// Reservation and holding share this one measure, so a full reply arriving
/// out of order never holds more than was reserved for it.
pub(super) fn reply_reservation(protocol: &ProtocolLimits) -> u64 {
    size_of::<Arrived>() as u64 + u64::from(protocol.max_packet) + 4
}

/// The least Slice source bytes one useful pass needs: the establishment,
/// one request's reply and the control allowance.
pub(super) fn minimum_source_bytes(protocol: &ProtocolLimits) -> u64 {
    HANDSHAKE_INPUT_BYTES + input_credit(protocol) + CONTROL_INPUT_BYTES
}

pub(super) enum Work {
    Listing,
    Probes(Vec<NameBindingProbe>),
}

/// A child path under `locator`, or None when `name` is not one bounded
/// path component (empty, `.`/`..`, `/` or NUL inside, or too long).
pub(super) fn child_path(locator: &[u8], name: &[u8], max_path: usize) -> Option<Vec<u8>> {
    if !single_component(name) {
        return None;
    }
    let mut path = Vec::with_capacity(locator.len() + 1 + name.len());
    path.extend_from_slice(locator);
    if locator != b"/" {
        path.push(b'/');
    }
    path.extend_from_slice(name);
    (path.len() <= max_path).then_some(path)
}

fn single_component(name: &[u8]) -> bool {
    !name.is_empty() && name != b"." && name != b".." && !name.contains(&b'/') && !name.contains(&0)
}

fn entry_kind(permissions: Option<u32>) -> BrowserEntryKind {
    match permissions.map(|mode| mode & wire::S_IFMT) {
        Some(wire::S_IFDIR) => BrowserEntryKind::Directory,
        Some(wire::S_IFREG) => BrowserEntryKind::File,
        Some(wire::S_IFLNK) => BrowserEntryKind::Symlink,
        Some(_) => BrowserEntryKind::Unsupported,
        None => BrowserEntryKind::Unknown,
    }
}

/// Facts exactly as reported: an absent size/mtime stays None, v3 mtimes
/// are whole seconds, and SFTP v3 has no cross-operation object identity.
fn native_entry(name: RawName, attrs: &Attrs) -> NativeEntry {
    NativeEntry {
        key: RawKey {
            name,
            comparator: BrowserComparator::NoGlobalOrder,
            facet: BrowserFacet::Name,
        },
        kind: entry_kind(attrs.permissions),
        identity: None,
        size: attrs.size,
        modified: attrs.mtime.map(|seconds| BrowserModifiedTime {
            unix_seconds: i64::from(seconds),
            nanoseconds: 0,
            precision: BrowserTimePrecision::Seconds,
        }),
        etag: None,
    }
}

/// STATUS codes as Browser failures. OpenSSH maps ENOENT, ENOTDIR, ELOOP and
/// EBADF all to NO_SUCH_FILE, so it is an ambiguous refusal, never proof that
/// a name is absent (B22).
fn status_failure(code: u32) -> BrowserFailure {
    refusal(match code {
        wire::FX_NO_SUCH_FILE | wire::FX_FAILURE => BrowserErrorCode::UnknownCause,
        wire::FX_PERMISSION_DENIED => BrowserErrorCode::PermissionDenied,
        wire::FX_NO_CONNECTION | wire::FX_CONNECTION_LOST => BrowserErrorCode::EndpointUnavailable,
        wire::FX_OP_UNSUPPORTED => BrowserErrorCode::UnsupportedPath,
        _ => BrowserErrorCode::Protocol,
    })
}

fn protocol_input() -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code: BrowserErrorCode::Protocol,
        limiting_axis: Some(BrowserLimitReason::ProtocolInput),
    }
}

fn expired() -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code: BrowserErrorCode::OperationExpired,
        limiting_axis: Some(BrowserLimitReason::Deadline),
    }
}

/// An engine error as a Browser failure; a channel that ended because of a
/// transport fault (input past its allowance, a refused rekey) reports that
/// fault.
pub(super) fn engine_failure(error: &EngineError, fault: Option<BrowserFailure>) -> BrowserFailure {
    match error {
        EngineError::Deadline => expired(),
        EngineError::ChannelEnded | EngineError::Pipe => {
            fault.unwrap_or_else(|| refusal(BrowserErrorCode::EndpointUnavailable))
        }
        EngineError::SubsystemRefused => refusal(BrowserErrorCode::UnsupportedPath),
        EngineError::Wire(_)
        | EngineError::PacketTooLarge { .. }
        | EngineError::UnknownReplyId(_)
        | EngineError::UnexpectedReply { .. } => protocol_input(),
        EngineError::Poisoned
        | EngineError::TooManyOutstanding
        | EngineError::UnknownHandle
        | EngineError::HandleBusy { .. }
        | EngineError::RequestTooLong => refusal(BrowserErrorCode::Protocol),
    }
}

fn add_cost(total: &mut WorkCost, delta: &WorkCost) {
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

/// Counters for evidence reports and tests; never a payment.
#[derive(Clone, Debug, Default)]
pub(super) struct OperationStats {
    pub host_key: Option<HostKeyDecision>,
    pub connected: bool,
    pub readdir_requests: u64,
    pub read_ahead_requests: u64,
    pub probe_requests: u64,
    pub max_inflight: usize,
    /// Largest read-ahead window: requests sent whose replies were not yet
    /// delivered in order (never above the configured read-ahead).
    pub max_window: u64,
    pub max_out_of_order: usize,
    /// Largest held plus reserved bytes (see `can_issue`).
    pub max_held_bytes: u64,
    pub eof_before_earlier_reply: u64,
    pub names_after_eof: u64,
    pub dot_entries: u64,
    pub unrepresentable: u64,
    pub decoded_entries: u64,
    pub delivered_entries: u64,
    pub batches: u64,
    pub refused_completions: u64,
    pub stopped_with_inflight: u64,
    pub late_replies: u64,
    pub abandoned_requests: u64,
    pub close_sent: bool,
    pub close_status: Option<u32>,
    pub cleanup_refused: Vec<CleanupAction>,
    /// Cleanup actions whose admitted allowance could not pay their message.
    pub cleanup_short: Vec<CleanupAction>,
    pub retired: Option<Retired>,
    pub disconnect_sent: bool,
    pub transport_exited: Option<bool>,
    pub source_bytes: u64,
    pub engine: Option<EngineStats>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum InFlightKind {
    OpenDir,
    ReadDir { read_ahead: bool },
    Probe(usize),
}

struct InFlight {
    id: u32,
    seq: u64,
    ticket: DispatchTicket,
    kind: InFlightKind,
    /// Charged when sent: paid whether or not a reply ever comes.
    fixed: WorkCost,
    /// Input reserved for its reply.
    credit: u64,
}

enum Decision {
    Observed(ObservationEvidence),
    Refused(BrowserFailure),
}

struct Arrived {
    reply: Reply,
    decision: Decision,
    kind: InFlightKind,
}

impl Arrived {
    /// What this reply holds: its owner and its payload's capacity. Never
    /// more than [`reply_reservation`]: the engine refuses a frame longer
    /// than the largest accepted packet, and the payload is a part of it.
    fn held(&self) -> u64 {
        (size_of::<Self>() + self.reply.payload.capacity()) as u64
    }
}

/// Decoded entries of one Observed READDIR reply, delivered in cuts that
/// fit each demand; every cut carries that reply's evidence.
struct ReadyReply {
    evidence: ObservationEvidence,
    entries: VecDeque<NativeEntry>,
    omissions: OmissionCounts,
    /// Raw name bytes of the entries still here.
    name_bytes: u64,
}

impl ReadyReply {
    fn held(&self) -> u64 {
        (size_of::<Self>() + self.entries.capacity() * size_of::<NativeEntry>()) as u64
            + self.name_bytes
    }
}

enum Terminal {
    End(Box<EnumerationEndEvidence>),
    ProbesFinished(usize),
    Failed(BrowserFailure),
    Stopped,
}

impl Terminal {
    fn step(&self) -> DriverStep {
        match self {
            Self::End(evidence) => DriverStep::End((**evidence).clone()),
            Self::ProbesFinished(completed) => DriverStep::ProbesFinished {
                completed: *completed,
            },
            Self::Failed(failure) => DriverStep::Failed(failure.clone()),
            Self::Stopped => DriverStep::Stopped,
        }
    }
}

/// The Slice's frozen cleanup allowance as tickets spend it.
struct CleanupLedger {
    calls: u64,
    bytes: u64,
    tasks: u32,
    deadline: Instant,
}

/// What one cleanup ticket may use: its own allowance within what the Slice
/// has left, until the earliest of its, the Slice's and the configured
/// deadline.
#[derive(Clone, Copy, Debug)]
struct CleanupBudget {
    calls: u64,
    bytes: u64,
    tasks: u32,
    deadline: Instant,
}

impl CleanupLedger {
    fn new(allowance: &CleanupAllowance, clock: &dyn BrowserClock) -> Self {
        Self {
            calls: allowance.calls,
            bytes: allowance.bytes,
            tasks: allowance.tasks,
            deadline: instant_at(clock, allowance.deadline),
        }
    }

    fn budget(
        &self,
        ticket: &CleanupTicket,
        clock: &dyn BrowserClock,
        wait: Duration,
    ) -> CleanupBudget {
        let allowance = &ticket.allowance;
        CleanupBudget {
            calls: allowance.calls.min(self.calls),
            bytes: allowance.bytes.min(self.bytes),
            tasks: allowance.tasks.min(self.tasks),
            deadline: instant_at(clock, allowance.deadline)
                .min(self.deadline)
                .min(Instant::now() + wait),
        }
    }

    fn spend(&mut self, calls: u64, bytes: u64, tasks: u32) {
        self.calls = self.calls.saturating_sub(calls);
        self.bytes = self.bytes.saturating_sub(bytes);
        self.tasks = self.tasks.saturating_sub(tasks);
    }
}

type PipeOf<T> = <<T as SftpTransport>::Connection as SftpConnection>::Pipe;

pub(crate) struct SftpOperation<S, T: SftpTransport> {
    slice: OperationSlice,
    grant: Option<SftpGrant>,
    reservations: Option<Box<dyn RetainedOwnership>>,
    preparation_cost: WorkCost,
    stop: SftpStop,
    authority: Arc<dyn OperationAuthority>,
    shared: Arc<DriverShared<S, T>>,
    work: Work,
    connection: Option<T::Connection>,
    engine: Option<Engine<PipeOf<T>>>,
    pending: Vec<ExitWatch>,
    handle: Option<HandleRef>,
    opened_at: Option<Tick>,
    inflight: Vec<InFlight>,
    arrived: BTreeMap<u64, Arrived>,
    next_seq: u64,
    deliver_seq: u64,
    ready: VecDeque<ReadyReply>,
    ready_probes: VecDeque<NameBindingProbeResult>,
    deliveries: BTreeMap<u64, (DispatchTicket, RequestOutcome)>,
    network_accounted: u64,
    cleanup_failed: bool,
    next_probe: usize,
    probes_delivered: usize,
    eof_seen: bool,
    eof_delivered: bool,
    failure: Option<BrowserFailure>,
    terminal: Option<Terminal>,
    end: Option<EnumerationEndEvidence>,
    cost: WorkCost,
    retained: Arc<RetainedBytes>,
    backpressure_deadline: Option<Tick>,
    stats: Arc<Mutex<OperationStats>>,
}

fn lock(stats: &Mutex<OperationStats>) -> MutexGuard<'_, OperationStats> {
    stats
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl<S: SftpBindingSource, T: SftpTransport> SftpOperation<S, T> {
    pub(super) fn new(
        prepared: PreparedOperation<SftpGrant>,
        work: Work,
        stop: SftpStop,
        authority: Arc<dyn OperationAuthority>,
        shared: Arc<DriverShared<S, T>>,
    ) -> Self {
        let PreparedOperation {
            slice,
            grant,
            reservations,
            preparation_cost,
        } = prepared;
        Self {
            slice,
            grant: Some(grant),
            reservations: Some(reservations),
            preparation_cost,
            stop,
            authority,
            shared,
            work,
            connection: None,
            engine: None,
            pending: Vec::new(),
            handle: None,
            opened_at: None,
            inflight: Vec::new(),
            arrived: BTreeMap::new(),
            next_seq: 0,
            deliver_seq: 0,
            ready: VecDeque::new(),
            ready_probes: VecDeque::new(),
            deliveries: BTreeMap::new(),
            network_accounted: 0,
            cleanup_failed: false,
            next_probe: 0,
            probes_delivered: 0,
            eof_seen: false,
            eof_delivered: false,
            failure: None,
            terminal: None,
            end: None,
            cost: WorkCost::default(),
            retained: Arc::new(RetainedBytes::default()),
            backpressure_deadline: None,
            stats: Arc::default(),
        }
    }

    /// Evidence counters (shared, so a report can read them after `finish`).
    pub(super) fn stats(&self) -> Arc<Mutex<OperationStats>> {
        Arc::clone(&self.stats)
    }

    fn now(&self) -> Tick {
        self.shared.clock.now()
    }

    fn deadline(&self) -> Instant {
        instant_at(&*self.shared.clock, self.slice.deadline)
    }

    fn terminate(&mut self, terminal: Terminal) -> DriverStep {
        let step = terminal.step();
        if let Terminal::Stopped = terminal {
            lock(&self.stats).stopped_with_inflight = self.inflight.len() as u64;
        }
        self.terminal = Some(terminal);
        step
    }

    fn fail(&mut self, mut failure: BrowserFailure) -> DriverStep {
        failure.omissions.unrepresentable = lock(&self.stats).unrepresentable;
        self.terminate(Terminal::Failed(failure))
    }

    fn reply_budget(&self) -> u64 {
        reply_reservation(&self.shared.config.protocol)
    }

    fn input_credit(&self) -> u64 {
        input_credit(&self.shared.config.protocol)
    }

    /// The Slice's input bound, cut below russh's own rekey threshold (R4).
    fn input_cap(&self) -> u64 {
        self.slice.limits.source_bytes.min(REKEY_SAFE_BYTES)
    }

    fn outstanding_credit(&self) -> u64 {
        self.inflight.iter().map(|inflight| inflight.credit).sum()
    }

    /// Requests sent whose replies are not yet delivered in order: the
    /// read-ahead window. An overtaking reply does not shrink it.
    fn window(&self) -> u64 {
        self.next_seq - self.deliver_seq
    }

    /// Bytes this operation holds: delivered batches the core still owns,
    /// out-of-order replies and decoded entries, at their allocated capacity.
    fn held_bytes(&self) -> u64 {
        let arrived: u64 = self.arrived.values().map(Arrived::held).sum();
        let ready: u64 = self.ready.iter().map(ReadyReply::held).sum();
        let probes = (self.ready_probes.len() * size_of::<NameBindingProbeResult>()) as u64;
        self.retained.get() + arrived + ready + probes
    }

    fn reserved_reply_bytes(&self) -> u64 {
        self.inflight.len() as u64 * self.reply_budget()
    }

    /// Peak held plus reserved bytes.
    fn note_peak(&self) {
        let held = self.held_bytes() + self.reserved_reply_bytes();
        let mut stats = lock(&self.stats);
        stats.max_held_bytes = stats.max_held_bytes.max(held);
    }

    /// Peaks of memory, the read-ahead window, replies held out of order
    /// (after every in-order reply was delivered) and requests in flight.
    fn note_held(&self) {
        self.note_peak();
        let mut stats = lock(&self.stats);
        stats.max_window = stats.max_window.max(self.window());
        stats.max_out_of_order = stats.max_out_of_order.max(self.arrived.len());
        stats.max_inflight = stats.max_inflight.max(self.inflight.len());
    }

    /// Before any read can need it: the connection may read what it has
    /// read, every outstanding reply's reservation (plus `extra` for a
    /// request about to be sent) and the control allowance, never past the
    /// Slice's input bound.
    fn grant_input(&self, extra: u64) {
        if let Some(connection) = &self.connection {
            let limit = connection
                .source_bytes()
                .saturating_add(self.outstanding_credit())
                .saturating_add(extra)
                .saturating_add(CONTROL_INPUT_BYTES)
                .min(self.input_cap());
            connection.set_input_limit(limit);
        }
    }

    /// One cleanup step's hard bound, opened only once its ticket is
    /// admitted: from `mark` (where the previous step, or cleanup itself,
    /// ended) the connection may move at most `bytes` read and written
    /// together, the transport's automatic replies included; past it the
    /// connection ends at once. The drain may read only what outstanding
    /// replies and control traffic need.
    fn bound_cleanup(&self, mark: Traffic, bytes: u64, drain: bool) {
        if let Some(connection) = &self.connection {
            connection.set_traffic_limit(mark.total().saturating_add(bytes));
            let input = if drain {
                connection
                    .source_bytes()
                    .saturating_add(self.outstanding_credit())
                    .saturating_add(CONTROL_INPUT_BYTES)
            } else {
                u64::MAX
            };
            connection.set_input_limit(input);
            // Only now, under this ticket's bounds, may traffic move again.
            connection.resume();
        }
    }

    /// Stop the connection's traffic and return its exact count. Cleanup
    /// pauses before its first ticket and at the end of every step, so
    /// nothing moves while no ticket is live (between tickets, or after a
    /// refusal or a short allowance) and each ticket pays exactly for what
    /// moved under it.
    fn pause_traffic(&self) -> Traffic {
        self.connection
            .as_ref()
            .map_or(Traffic::default(), |connection| connection.pause())
    }

    /// The connection already ended at a bound (input or cleanup traffic)
    /// or by a refused rekey: nothing is sent on it again, and ending it
    /// locally needs no cleanup ticket.
    fn connection_ended(&self) -> bool {
        self.connection
            .as_ref()
            .is_some_and(|connection| connection.fault().is_some())
    }

    fn engine_failure(&self, error: &EngineError) -> BrowserFailure {
        let fault = self
            .connection
            .as_ref()
            .and_then(|connection| connection.fault());
        engine_failure(error, fault)
    }

    /// Open the browse channel and run INIT/VERSION on it.
    async fn open_channel(
        connection: &mut T::Connection,
        protocol: wire::ProtocolLimits,
        deadline: Instant,
    ) -> Result<Engine<PipeOf<T>>, BrowserFailure> {
        let pipe = connection.open_sftp(deadline).await?;
        Engine::start(pipe, protocol, deadline)
            .await
            .map_err(|error| engine_failure(&error, connection.fault()))
    }

    fn decide(&self, ticket: DispatchTicket, outcome: RequestOutcome) -> Decision {
        match self.authority.complete_request(ticket, outcome) {
            CompletionDecision::Observed(observed) => Decision::Observed(observed.evidence),
            CompletionDecision::Refused(refused) => {
                lock(&self.stats).refused_completions += 1;
                Decision::Refused(refused.failure)
            }
            CompletionDecision::InvalidTicket(_) => {
                lock(&self.stats).refused_completions += 1;
                Decision::Refused(refusal(BrowserErrorCode::Protocol))
            }
        }
    }

    /// Connect (DNS, TCP, handshake with the pinned host key,
    /// authentication), open the browse channel and run INIT/VERSION: one
    /// Authenticate dispatch, reading at most its handshake reservation.
    async fn establish(&mut self) -> Result<(), BrowserFailure> {
        if self.grant.is_none() {
            return Err(refusal(BrowserErrorCode::Protocol));
        }
        let intent = RequestIntent {
            action: AccessAction::Authenticate,
            scope: self.slice.scope.clone(),
            attempt: 1,
            requested_deadline: crate::workspace_browser::policy::after(
                self.now(),
                self.slice.limits.connect,
            )
            .min(self.slice.deadline),
            reserved_input_bytes: self.slice.limits.handshake_input_bytes,
        };
        let ticket = self.authority.admit_request(&self.slice, intent)?;
        let fixed = WorkCost {
            logical_requests: 1,
            physical_attempts: 1,
            ..WorkCost::default()
        };
        add_cost(&mut self.cost, &fixed);
        let wall_deadline = self.deadline();
        let deadline = instant_at(&*self.shared.clock, ticket.deadline)
            .min(wall_deadline)
            .min(Instant::now() + self.shared.config.transport.connect);
        let input_limit = self
            .slice
            .limits
            .handshake_input_bytes
            .min(self.input_cap());
        let shared = Arc::clone(&self.shared);
        let result = match self.grant.as_ref() {
            Some(grant) => {
                shared
                    .transport
                    .connect(ConnectRequest {
                        grant,
                        limits: &shared.config.transport,
                        deadline: wall_deadline,
                        connect_deadline: deadline,
                        stop: &self.stop,
                        input_limit,
                    })
                    .await
            }
            None => unreachable!("checked above"),
        };
        let binding = shared.config.binding.clone();
        let mut response = WorkCost::default();
        let outcome: Result<(), BrowserFailure> = match result {
            Ok(mut connection) => {
                if let Some(observed) = connection.observed_host_key() {
                    shared
                        .source
                        .report_host_key(&binding, observed, HostKeyDecision::Matched);
                }
                lock(&self.stats).host_key = Some(HostKeyDecision::Matched);
                response.authentications = 1;
                let opened = tokio::select! {
                    biased;
                    () = self.stop.stopped() => Err(refusal(BrowserErrorCode::Cancelled)),
                    () = sleep_until(deadline) => Err(if Instant::now() >= wall_deadline {
                        expired()
                    } else {
                        refusal(BrowserErrorCode::EndpointUnavailable)
                    }),
                    opened = Self::open_channel(&mut connection, shared.config.protocol, deadline) => opened,
                };
                response.source_bytes = connection.source_bytes();
                self.connection = Some(connection);
                opened
                    .map_err(|failure| {
                        if failure.code == BrowserErrorCode::OperationExpired
                            && Instant::now() < wall_deadline
                        {
                            refusal(BrowserErrorCode::EndpointUnavailable)
                        } else {
                            failure
                        }
                    })
                    .map(|engine| {
                        lock(&self.stats).connected = true;
                        self.engine = Some(engine);
                    })
            }
            Err(failure) => {
                if let Some((observed, decision)) = &failure.host_key {
                    shared.source.report_host_key(&binding, observed, *decision);
                    lock(&self.stats).host_key = Some(*decision);
                }
                if failure.authentication_attempted {
                    response.authentications = 1;
                }
                response.source_bytes = failure.source_bytes;
                self.pending.extend(failure.pending);
                Err(failure.failure)
            }
        };
        self.network_accounted = self
            .connection
            .as_ref()
            .map_or(self.network_accounted, |c| c.source_bytes());
        add_cost(&mut self.cost, &response);
        let mut cost = fixed;
        add_cost(&mut cost, &response);
        let decision = self.decide(
            ticket,
            RequestOutcome {
                completed_at: self.now(),
                result: outcome.clone(),
                cost,
            },
        );
        outcome?;
        // The channel is up: from now on the connection may read only what
        // outstanding replies and control traffic need.
        self.grant_input(0);
        match decision {
            Decision::Observed(_) => Ok(()),
            Decision::Refused(failure) => Err(failure),
        }
    }

    fn can_issue(&self) -> Result<(), BrowserFailure> {
        let limits = &self.slice.limits;
        // Sent requests are already charged (fixed cost at dispatch).
        if self.cost.logical_requests >= limits.logical_requests
            || self.cost.physical_attempts >= limits.physical_attempts
        {
            return Err(limit(BrowserLimitReason::Requests));
        }
        // Input: what was read, what outstanding replies may still bring,
        // this request's reservation and the control allowance, within the
        // Slice's (rekey-safe) source bytes. A pass ends here, before the
        // connection's input bound could cut a legitimate reply.
        let read = self
            .connection
            .as_ref()
            .map_or(0, |connection| connection.source_bytes());
        let input = read
            .saturating_add(self.outstanding_credit())
            .saturating_add(self.input_credit())
            .saturating_add(CONTROL_INPUT_BYTES);
        if input > self.input_cap() {
            return Err(limit(BrowserLimitReason::Bytes));
        }
        // Memory: everything held plus a full reply for every outstanding
        // request and this one (B16: overtaking replies cannot accumulate).
        let reserved = (self.inflight.len() as u64 + 1) * self.reply_budget();
        if self.held_bytes() + reserved > limits.retained_bytes {
            return Err(limit(BrowserLimitReason::Bytes));
        }
        Ok(())
    }

    /// Dispatch one request under a fresh ticket. Its fixed cost is charged
    /// and its reply's input granted before it is sent. Sends are bounded by
    /// the operation deadline and never raced with stop (a half-sent frame
    /// would poison the channel).
    async fn dispatch(
        &mut self,
        kind: InFlightKind,
        op: Op,
        handle: Option<HandleRef>,
        path: Option<Vec<u8>>,
        action: AccessAction,
        scope: NativeScope,
    ) -> Result<(), BrowserFailure> {
        if self.engine.is_none() {
            return Err(refusal(BrowserErrorCode::Protocol));
        }
        let credit = self.input_credit();
        let intent = RequestIntent {
            action,
            scope,
            attempt: 1,
            requested_deadline: self.slice.deadline,
            reserved_input_bytes: credit,
        };
        let ticket = self.authority.admit_request(&self.slice, intent)?;
        let fixed = WorkCost {
            logical_requests: 1,
            physical_attempts: 1,
            read_ahead: u64::from(matches!(kind, InFlightKind::ReadDir { read_ahead: true })),
            ..WorkCost::default()
        };
        add_cost(&mut self.cost, &fixed);
        self.grant_input(credit);
        let deadline = self.deadline();
        let sent = match self.engine.as_mut() {
            Some(engine) => engine.send(op, handle, path.as_deref(), deadline).await,
            None => Err(EngineError::Poisoned),
        };
        match sent {
            Ok(id) => {
                let seq = self.next_seq;
                if kind != InFlightKind::OpenDir {
                    self.next_seq += 1;
                }
                self.inflight.push(InFlight {
                    id,
                    seq,
                    ticket,
                    kind,
                    fixed,
                    credit,
                });
                {
                    let mut stats = lock(&self.stats);
                    match kind {
                        InFlightKind::ReadDir { read_ahead } => {
                            stats.readdir_requests += 1;
                            stats.read_ahead_requests += u64::from(read_ahead);
                        }
                        InFlightKind::Probe(_) => stats.probe_requests += 1,
                        InFlightKind::OpenDir => {}
                    }
                }
                self.note_held();
                Ok(())
            }
            Err(error) => {
                let failure = self.engine_failure(&error);
                self.decide(
                    ticket,
                    RequestOutcome {
                        completed_at: self.now(),
                        result: Err(failure.clone()),
                        cost: fixed,
                    },
                );
                self.grant_input(0);
                Err(failure)
            }
        }
    }

    /// Await one reply, raced only with stop and the operation deadline
    /// (`next_reply` is cancel-safe). On stop it returns without a reply.
    async fn await_reply(&mut self) -> Result<(), BrowserFailure> {
        let deadline = self.deadline();
        let Some(engine) = self.engine.as_mut() else {
            return Err(refusal(BrowserErrorCode::Protocol));
        };
        let reply = tokio::select! {
            biased;
            () = self.stop.stopped() => return Ok(()),
            () = sleep_until(deadline) => return Err(expired()),
            reply = engine.next_reply() => reply,
        };
        match reply {
            Ok(reply) => self.on_reply(reply),
            Err(error) => Err(self.engine_failure(&error)),
        }
    }

    fn on_reply(&mut self, reply: Reply) -> Result<(), BrowserFailure> {
        let Some(position) = self
            .inflight
            .iter()
            .position(|inflight| inflight.id == reply.id)
        else {
            return Err(refusal(BrowserErrorCode::Protocol));
        };
        let inflight = self.inflight.swap_remove(position);
        let result = match reply.kind {
            wire::FXP_STATUS => {
                match wire::read_status(&reply.payload, &self.shared.config.protocol) {
                    Ok(status) if matches!(status.code, wire::FX_OK | wire::FX_EOF) => Ok(()),
                    Ok(status) => Err(status_failure(status.code)),
                    Err(_) => Err(protocol_input()),
                }
            }
            _ => Ok(()),
        };
        // The fixed part was charged at dispatch; the reply adds its bytes.
        let received = self
            .connection
            .as_ref()
            .map_or(self.network_accounted, |c| c.source_bytes());
        let response = WorkCost {
            source_bytes: received.saturating_sub(self.network_accounted),
            decoded_bytes: reply.payload.len() as u64,
            ..WorkCost::default()
        };
        self.network_accounted = received;
        add_cost(&mut self.cost, &response);
        let mut cost = inflight.fixed;
        add_cost(&mut cost, &response);
        let outcome = RequestOutcome {
            completed_at: self.now(),
            result,
            cost,
        };
        let decision = if (matches!(inflight.kind, InFlightKind::ReadDir { .. })
            && reply.kind == wire::FXP_NAME)
            || matches!(inflight.kind, InFlightKind::Probe(_))
        {
            match self.authority.admit_delivery(&inflight.ticket) {
                Ok(()) => {
                    let evidence = ObservationEvidence {
                        interval: ObservationInterval {
                            start: inflight.ticket.dispatched_at,
                            end: outcome.completed_at,
                        },
                        native_sequence:
                            crate::workspace_browser::contract::NativeObservationSequence(
                                inflight.ticket.id.0,
                            ),
                        entry_generation: None,
                        directory_epoch: inflight.ticket.directory_epoch,
                        capability_epoch: inflight.ticket.capability_epoch,
                    };
                    self.deliveries
                        .insert(inflight.ticket.id.0, (inflight.ticket, outcome));
                    Decision::Observed(evidence)
                }
                Err(refused) => {
                    let _ = self.decide(inflight.ticket, outcome);
                    Decision::Refused(refused.failure)
                }
            }
        } else {
            self.decide(inflight.ticket, outcome)
        };
        // This reply's reservation is spent.
        self.grant_input(0);
        if inflight.kind == InFlightKind::OpenDir {
            return self.on_opendir(reply, decision);
        }
        if let InFlightKind::ReadDir { .. } = inflight.kind
            && reply.kind == wire::FXP_STATUS
        {
            // An EOF (or error) ends issuing at once, but never the pass:
            // earlier READDIRs must still be answered and delivered (B06).
            self.eof_seen = true;
            let earlier = self.inflight.iter().any(|other| {
                matches!(other.kind, InFlightKind::ReadDir { .. }) && other.seq < inflight.seq
            });
            if earlier {
                lock(&self.stats).eof_before_earlier_reply += 1;
            }
        }
        let arrived = Arrived {
            reply,
            decision,
            kind: inflight.kind,
        };
        // It takes over its request's reservation and never holds more.
        if arrived.held() > self.reply_budget() {
            return Err(protocol_input());
        }
        self.arrived.insert(inflight.seq, arrived);
        // Memory peaks with the reply held; what stays out of order is what
        // remains after delivering every reply that is now in order.
        self.note_peak();
        self.deliver_in_order();
        self.note_held();
        Ok(())
    }

    fn on_opendir(&mut self, reply: Reply, decision: Decision) -> Result<(), BrowserFailure> {
        match (reply.kind, decision) {
            (wire::FXP_HANDLE, decision) => {
                let Some(engine) = self.engine.as_mut() else {
                    return Err(refusal(BrowserErrorCode::Protocol));
                };
                // Adopt even a refused completion: the server holds the
                // handle, and finish must CLOSE it.
                let handle = engine
                    .adopt_handle(&reply.payload)
                    .map_err(|error| self.engine_failure(&error))?;
                self.handle = Some(handle);
                if let Decision::Refused(failure) = decision {
                    self.failure.get_or_insert(failure);
                }
                Ok(())
            }
            (wire::FXP_STATUS, Decision::Observed(_)) => {
                let status = wire::read_status(&reply.payload, &self.shared.config.protocol)
                    .map_err(|_| protocol_input())?;
                // OPENDIR on a missing path, a file or behind a symlink loop
                // is NO_SUCH_FILE alike: an ambiguous refusal.
                Err(status_failure(status.code))
            }
            (_, Decision::Refused(failure)) => Err(failure),
            (_, Decision::Observed(_)) => Err(protocol_input()),
        }
    }

    fn deliver_in_order(&mut self) {
        while let Some(arrived) = self.arrived.remove(&self.deliver_seq) {
            self.deliver_seq += 1;
            let held = arrived.held();
            let evidence = match arrived.decision {
                Decision::Observed(evidence) => evidence,
                Decision::Refused(failure) => {
                    // Refused publication: nothing of this reply is used.
                    self.failure.get_or_insert(failure);
                    continue;
                }
            };
            match arrived.kind {
                InFlightKind::Probe(index) => self.deliver_probe(index, &arrived.reply, evidence),
                _ => self.deliver_listing(&arrived.reply, held, evidence),
            }
        }
    }

    /// `held` is what the reply holds as it arrived ([`Arrived::held`]).
    fn deliver_listing(&mut self, reply: &Reply, held: u64, evidence: ObservationEvidence) {
        if self.failure.is_some() {
            // The pass already ends: nothing more is decoded.
            return;
        }
        match reply.kind {
            wire::FXP_NAME => {
                let max_name = self
                    .shared
                    .config
                    .max_name_bytes
                    .min(MAX_BROWSER_RAW_NAME_BYTES);
                // Which names become entries: a single bounded path component
                // (RawName::new accepts exactly these); dots are skipped and
                // the rest counted, never truncated or re-spelled.
                let keep = |name: &[u8]| single_component(name) && name.len() <= max_name;
                // First pass, allocating nothing: what this reply decodes to.
                let mut count = 0usize;
                let mut name_bytes = 0u64;
                let measured =
                    wire::visit_names(&reply.payload, &self.shared.config.protocol, |entry| {
                        if keep(entry.filename) {
                            count += 1;
                            name_bytes += entry.filename.len() as u64;
                        }
                    });
                if measured.is_err() {
                    self.failure.get_or_insert(protocol_input());
                    return;
                }
                // Everything held while it decodes: what the operation holds,
                // this raw reply (as it was held on arrival), its decoded
                // entries and a reservation for every request still in
                // flight. Refused before allocating.
                let decoded = (size_of::<ReadyReply>() + count * size_of::<NativeEntry>()) as u64
                    + name_bytes;
                let peak = self.held_bytes() + held + decoded + self.reserved_reply_bytes();
                if peak > self.slice.limits.retained_bytes {
                    self.failure.get_or_insert(limit(BrowserLimitReason::Bytes));
                    return;
                }
                {
                    let mut stats = lock(&self.stats);
                    stats.max_held_bytes = stats.max_held_bytes.max(peak);
                }
                let mut entries = VecDeque::with_capacity(count);
                let mut omissions = OmissionCounts::default();
                let mut dots = 0u64;
                let decoded =
                    wire::visit_names(&reply.payload, &self.shared.config.protocol, |entry| {
                        if entry.filename == b"." || entry.filename == b".." {
                            dots += 1;
                        } else if !keep(entry.filename) {
                            omissions.unrepresentable += 1;
                        } else if let Ok(name) = RawName::new(entry.filename.to_vec(), max_name) {
                            entries.push_back(native_entry(name, &entry.attrs));
                        } else {
                            omissions.unrepresentable += 1;
                        }
                    });
                if decoded.is_err() {
                    self.failure.get_or_insert(protocol_input());
                    return;
                }
                {
                    let mut stats = lock(&self.stats);
                    stats.dot_entries += dots;
                    stats.unrepresentable += omissions.unrepresentable;
                    stats.decoded_entries += entries.len() as u64;
                    if self.eof_delivered {
                        stats.names_after_eof += entries.len() as u64 + omissions.unrepresentable;
                    }
                }
                self.cost.entries += entries.len() as u64;
                self.ready.push_back(ReadyReply {
                    evidence,
                    entries,
                    omissions,
                    name_bytes,
                });
            }
            wire::FXP_STATUS => {
                match wire::read_status(&reply.payload, &self.shared.config.protocol) {
                    Ok(status) if status.code == wire::FX_EOF => self.eof_delivered = true,
                    Ok(status) => {
                        self.failure.get_or_insert(status_failure(status.code));
                    }
                    Err(_) => {
                        self.failure.get_or_insert(protocol_input());
                    }
                }
            }
            _ => {
                self.failure.get_or_insert(protocol_input());
            }
        }
    }

    fn deliver_probe(&mut self, index: usize, reply: &Reply, evidence: ObservationEvidence) {
        let Work::Probes(probes) = &self.work else {
            return;
        };
        let Some(probe) = probes.get(index).cloned() else {
            return;
        };
        let finding = match reply.kind {
            wire::FXP_ATTRS => {
                match wire::read_attrs_reply(&reply.payload, &self.shared.config.protocol) {
                    Ok(attrs) => ProbeFinding::PresentAt {
                        entry: native_entry(probe.key.name.clone(), &attrs),
                        actual_name: None,
                    },
                    Err(_) => {
                        self.failure.get_or_insert(protocol_input());
                        return;
                    }
                }
            }
            wire::FXP_STATUS => {
                match wire::read_status(&reply.payload, &self.shared.config.protocol) {
                    Ok(status) => ProbeFinding::Indeterminate {
                        failure: Some(status_failure(status.code)),
                    },
                    Err(_) => {
                        self.failure.get_or_insert(protocol_input());
                        return;
                    }
                }
            }
            _ => {
                self.failure.get_or_insert(protocol_input());
                return;
            }
        };
        self.ready_probes.push_back(NameBindingProbeResult {
            probe,
            evidence,
            finding,
        });
    }

    /// Cut the next batch from the oldest decoded reply under the demand's
    /// entry/byte bounds and the Slice's entry, batch and retained limits.
    fn take_batch(&mut self, demand: BatchDemand) -> Option<Result<NativeBatch, BrowserFailure>> {
        while let Some(front) = self.ready.front() {
            let sequence = front.evidence.native_sequence.0;
            let Some((ticket, _)) = self.deliveries.get(&sequence) else {
                return Some(Err(refusal(BrowserErrorCode::Protocol)));
            };
            if let Err(refused) = self.authority.admit_delivery(ticket) {
                return Some(Err(refused.failure));
            }
            if !front.entries.is_empty() {
                break;
            }
            self.ready.pop_front();
            if let Some((ticket, outcome)) = self.deliveries.remove(&sequence)
                && let Decision::Refused(failure) = self.decide(ticket, outcome)
            {
                return Some(Err(failure));
            }
            self.grant_input(0);
        }
        let held = self.held_bytes() + self.reserved_reply_bytes();
        let front = self.ready.front_mut()?;
        let limits = &self.slice.limits;
        let delivered = lock(&self.stats).delivered_entries;
        let remaining = limits.entries.saturating_sub(delivered);
        if remaining == 0 {
            return Some(Err(limit(BrowserLimitReason::Entries)));
        }
        let batches = lock(&self.stats).batches;
        if batches >= limits.batches {
            return Some(Err(limit(BrowserLimitReason::Requests)));
        }
        let most = demand
            .entries
            .min(usize::try_from(remaining).unwrap_or(usize::MAX))
            .min(front.entries.len());
        // Size the cut first (the Vec is exactly `take` long), then check
        // every bound, and only then move entries out of the reply.
        let mut take = 0;
        let mut names = 0u64;
        for next in front.entries.iter().take(most) {
            let name = next.key.name.bytes().len() as u64;
            let bytes = (size_of::<NativeBatch>() + (take + 1) * size_of::<NativeEntry>()) as u64;
            if bytes + names + name > demand.retained_bytes as u64 {
                break;
            }
            names += name;
            take += 1;
        }
        if take == 0 {
            return Some(Err(limit(BrowserLimitReason::Bytes)));
        }
        // The names move from the reply into the batch; the batch's own
        // allocation is new and must still fit everything held and reserved.
        let allocation = (size_of::<NativeBatch>() + take * size_of::<NativeEntry>()) as u64;
        if held + allocation > limits.retained_bytes {
            return Some(Err(limit(BrowserLimitReason::Bytes)));
        }
        let entries: Vec<NativeEntry> = front.entries.drain(..take).collect();
        front.name_bytes = front.name_bytes.saturating_sub(names);
        let evidence = front.evidence.clone();
        let omissions = std::mem::take(&mut front.omissions);
        if front.entries.is_empty() {
            self.ready.pop_front();
            if let Some((ticket, outcome)) = self.deliveries.remove(&evidence.native_sequence.0)
                && let Decision::Refused(failure) = self.decide(ticket, outcome)
            {
                return Some(Err(failure));
            }
        }
        {
            let mut stats = lock(&self.stats);
            stats.delivered_entries += entries.len() as u64;
            stats.batches += 1;
        }
        let batch = NativeBatch {
            entries,
            scope: NativeScope::Directory,
            evidence,
            basis: CompletenessBasis::ServerReported,
            omissions,
            // SFTP v3 has no object identity: a same-name directory
            // replacement is undetectable. OPENDIR resolved it as a directory.
            directory: DirectoryObservation::NotObservable,
            ownership: Box::new(BatchPayment::new(
                allocation + names,
                Arc::clone(&self.retained),
            )),
        };
        self.note_held();
        Some(Ok(batch))
    }

    fn end_listing(&mut self) -> DriverStep {
        let stats = lock(&self.stats).clone();
        let start = self.opened_at.unwrap_or(self.slice.deadline);
        let evidence = EnumerationEndEvidence {
            pass: self.slice.pass,
            directory_epoch: self.slice.directory.directory_epoch,
            capability_epoch: self.slice.capability_epoch,
            scope: self.slice.scope.clone(),
            interval: ObservationInterval {
                start,
                end: self.now().max(start),
            },
            signal: CompletionSignal::EofAndAllPriorReplies,
            legal_protocol_end: true,
            all_dispatched_results_processed: self.inflight.is_empty()
                && self.arrived.is_empty()
                && self.deliveries.is_empty(),
            binding_and_query_still_applicable: true,
            consistency: PageConsistency::TraversalObservation,
            // EOF says only what the server reported: OpenSSH skips entries
            // whose lstat fails and still ends with EOF (B21). Names after an
            // in-order EOF make even that report incoherent.
            basis: if stats.names_after_eof > 0 {
                CompletenessBasis::Unknown
            } else {
                CompletenessBasis::ServerReported
            },
            omissions: OmissionCounts {
                unrepresentable: stats.unrepresentable,
                client_skipped: 0,
                server_skipped: None,
                known_truncated: false,
            },
        };
        self.end = Some(evidence.clone());
        self.terminate(Terminal::End(Box::new(evidence)))
    }

    async fn next_listing(&mut self, demand: BatchDemand) -> DriverStep {
        let readahead = u64::from(self.shared.config.protocol.readahead);
        loop {
            if self.stop.is_stopped() {
                return self.terminate(Terminal::Stopped);
            }
            if let Some(batch) = self.take_batch(demand) {
                return match batch {
                    Ok(batch) => DriverStep::Batch(batch),
                    Err(failure) => self.fail(failure),
                };
            }
            if let Some(failure) = self.failure.clone() {
                return self.fail(failure);
            }
            if self.eof_delivered && self.inflight.is_empty() && self.arrived.is_empty() {
                return self.end_listing();
            }
            if self.now() >= self.slice.deadline {
                return self.fail(expired());
            }
            if self.engine.is_none() {
                if let Err(failure) = self.establish().await {
                    // A stop observed while connecting ends as Stopped.
                    if self.stop.is_stopped() {
                        return self.terminate(Terminal::Stopped);
                    }
                    return self.fail(failure);
                }
                continue;
            }
            if self.handle.is_none() {
                if self.opened_at.is_none() {
                    if let Err(failure) = self.can_issue() {
                        return self.fail(failure);
                    }
                    self.opened_at = Some(self.now());
                    let path = self.slice.directory.locator.clone();
                    if let Err(failure) = self
                        .dispatch(
                            InFlightKind::OpenDir,
                            Op::OpenDir,
                            None,
                            Some(path),
                            AccessAction::Enumerate,
                            NativeScope::Directory,
                        )
                        .await
                    {
                        return self.fail(failure);
                    }
                }
            } else {
                while !self.eof_seen
                    && self.failure.is_none()
                    && self.window() < readahead
                    && self.can_issue().is_ok()
                {
                    let read_ahead = self.window() > 0;
                    if let Err(failure) = self
                        .dispatch(
                            InFlightKind::ReadDir { read_ahead },
                            Op::ReadDir,
                            self.handle,
                            None,
                            AccessAction::Enumerate,
                            NativeScope::Directory,
                        )
                        .await
                    {
                        return self.fail(failure);
                    }
                }
            }
            if self.inflight.is_empty() {
                // Nothing in flight, nothing ready and the stream not ended:
                // a Slice bound stops this pass (Partial with restart).
                let failure = self
                    .can_issue()
                    .err()
                    .unwrap_or_else(|| refusal(BrowserErrorCode::Protocol));
                return self.fail(failure);
            }
            if let Err(failure) = self.await_reply().await {
                return self.fail(failure);
            }
        }
    }

    async fn next_probe(&mut self) -> DriverStep {
        let readahead = u64::from(self.shared.config.protocol.readahead);
        loop {
            if self.stop.is_stopped() {
                return self.terminate(Terminal::Stopped);
            }
            if let Some(result) = self.ready_probes.pop_front() {
                self.probes_delivered += 1;
                let Some((ticket, outcome)) =
                    self.deliveries.remove(&result.evidence.native_sequence.0)
                else {
                    return self.fail(refusal(BrowserErrorCode::Protocol));
                };
                if let Err(refused) = self.authority.admit_delivery(&ticket) {
                    let _ = self.decide(ticket, outcome);
                    return self.fail(refused.failure);
                }
                if let Decision::Refused(failure) = self.decide(ticket, outcome) {
                    return self.fail(failure);
                }
                let bytes = (size_of::<NameBindingProbeResult>()
                    + result.probe.directory.locator.capacity()
                    + result.probe.directory.root.0.capacity()
                    + result.probe.key.name.capacity() * 3) as u64;
                return DriverStep::Probe {
                    result,
                    ownership: Box::new(BatchPayment::new(bytes, Arc::clone(&self.retained))),
                };
            }
            if let Some(failure) = self.failure.clone() {
                return self.fail(failure);
            }
            let total = match &self.work {
                Work::Probes(probes) => probes.len(),
                Work::Listing => 0,
            };
            if self.probes_delivered >= total && self.inflight.is_empty() {
                return self.terminate(Terminal::ProbesFinished(self.probes_delivered));
            }
            if self.now() >= self.slice.deadline {
                return self.fail(expired());
            }
            if self.engine.is_none() {
                if let Err(failure) = self.establish().await {
                    // A stop observed while connecting ends as Stopped.
                    if self.stop.is_stopped() {
                        return self.terminate(Terminal::Stopped);
                    }
                    return self.fail(failure);
                }
                continue;
            }
            while self.next_probe < total
                && self.failure.is_none()
                && self.window() < readahead
                && self.can_issue().is_ok()
            {
                let index = self.next_probe;
                let Work::Probes(probes) = &self.work else {
                    break;
                };
                let probe = &probes[index];
                let max_path = self.shared.config.protocol.max_path as usize;
                let Some(path) = child_path(
                    &self.slice.directory.locator,
                    probe.key.name.bytes(),
                    max_path,
                ) else {
                    return self.fail(refusal(BrowserErrorCode::UnsupportedPath));
                };
                let scope = NativeScope::NameBinding {
                    key: probe.key.clone(),
                };
                self.next_probe += 1;
                if let Err(failure) = self
                    .dispatch(
                        InFlightKind::Probe(index),
                        Op::Lstat,
                        None,
                        Some(path),
                        AccessAction::ProbeName,
                        scope,
                    )
                    .await
                {
                    return self.fail(failure);
                }
            }
            if self.inflight.is_empty() {
                let failure = self
                    .can_issue()
                    .err()
                    .unwrap_or_else(|| refusal(BrowserErrorCode::Protocol));
                return self.fail(failure);
            }
            if let Err(failure) = self.await_reply().await {
                return self.fail(failure);
            }
        }
    }

    /// Preserve received input even when no complete frame could be decoded.
    /// Before a request id arrives, the oldest outstanding dispatch pays the
    /// transport input; once present, the frame's id identifies its owner.
    fn charge_partial_input(&mut self, received: u64, late: bool) -> u64 {
        let id = self.engine.as_ref().and_then(Engine::partial_reply_id);
        let target = id
            .and_then(|id| self.inflight.iter().position(|request| request.id == id))
            .or_else(|| {
                self.inflight
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, request)| request.seq)
                    .map(|(index, _)| index)
            });
        let Some(index) = target else { return 0 };
        let bytes = received.saturating_sub(self.network_accounted);
        let cost = WorkCost {
            source_bytes: bytes,
            late_bytes: if late { bytes } else { 0 },
            ..WorkCost::default()
        };
        add_cost(&mut self.inflight[index].fixed, &cost);
        add_cost(&mut self.cost, &cost);
        self.network_accounted = received;
        bytes
    }

    fn complete_cleanup(&mut self, ticket: CleanupTicket, cost: WorkCost) {
        let action = ticket.action;
        let over_budget = cost.cleanup_bytes > ticket.allowance.bytes
            || cost.cleanup_calls > ticket.allowance.calls;
        if self.authority.complete_cleanup(ticket, cost).is_err() || over_budget {
            self.cleanup_failed = true;
            self.failure.get_or_insert_with(protocol_input);
            self.cleanup_refused(action);
        }
    }

    fn cleanup_refused(&self, action: CleanupAction) {
        lock(&self.stats).cleanup_refused.push(action);
    }

    fn cleanup_short(&self, action: CleanupAction) {
        lock(&self.stats).cleanup_short.push(action);
    }

    /// Collect every dispatched reply (`ConsumeFinalControlReply`; each
    /// ticket completes with its fixed cost plus the late bytes), then CLOSE
    /// the handle and await its STATUS (`CloseOwnedHandle`), each within its
    /// own ticket's allowance. The connection is paused between steps:
    /// `mark` is its exact count where the previous step (or cleanup itself)
    /// ended, a step opens its bound only once its ticket is admitted, and
    /// pauses again for its final count before the ticket completes.
    async fn settle_protocol(
        &mut self,
        ledger: &mut CleanupLedger,
        cleanup: &mut WorkCost,
        mark: &mut Traffic,
    ) {
        if self.connection_ended() || self.engine.as_ref().is_none_or(Engine::is_poisoned) {
            return;
        }
        let clock = Arc::clone(&self.shared.clock);
        let settle_wait = self.shared.config.transport.settle_wait;
        if !self.inflight.is_empty() {
            match self
                .authority
                .admit_cleanup(self.slice.id, CleanupAction::ConsumeFinalControlReply)
            {
                Ok(ticket) => {
                    let budget = ledger.budget(&ticket, &*clock, settle_wait);
                    let mut charged_reply_bytes = 0u64;
                    let late_budget = self
                        .outstanding_credit()
                        .min(self.input_cap().saturating_sub(mark.received));
                    while !self.inflight.is_empty() && Instant::now() < budget.deadline {
                        // Reserved late replies keep their original input
                        // credit; the cleanup ticket pays only extra traffic.
                        // Past the combined bound the connection ends.
                        self.bound_cleanup(*mark, budget.bytes.saturating_add(late_budget), true);
                        let Some(engine) = self.engine.as_mut() else {
                            break;
                        };
                        let Ok(Ok(reply)) = timeout_at(budget.deadline, engine.next_reply()).await
                        else {
                            break;
                        };
                        let Some(position) = self
                            .inflight
                            .iter()
                            .position(|inflight| inflight.id == reply.id)
                        else {
                            break;
                        };
                        let inflight = self.inflight.swap_remove(position);
                        let received = self
                            .connection
                            .as_ref()
                            .map_or(self.network_accounted, |c| c.source_bytes());
                        let received = received.saturating_sub(self.network_accounted);
                        self.network_accounted = self.network_accounted.saturating_add(received);
                        charged_reply_bytes = charged_reply_bytes.saturating_add(received);
                        // Actual network bytes, including framing, belong to this dispatched reply.
                        let late = WorkCost {
                            source_bytes: received,
                            late_bytes: received,
                            ..WorkCost::default()
                        };
                        add_cost(&mut self.cost, &late);
                        let mut cost = inflight.fixed;
                        add_cost(&mut cost, &late);
                        lock(&self.stats).late_replies += 1;
                        // Completed for accounting only: nothing is published.
                        self.authority.complete_request(
                            inflight.ticket,
                            RequestOutcome {
                                completed_at: clock.now(),
                                result: Ok(()),
                                cost,
                            },
                        );
                        if inflight.kind == InFlightKind::OpenDir
                            && reply.kind == wire::FXP_HANDLE
                            && let Some(engine) = self.engine.as_mut()
                            && let Ok(handle) = engine.adopt_handle(&reply.payload)
                        {
                            self.handle = Some(handle);
                        }
                    }
                    // Paused before the ticket completes: nothing moves
                    // until the next ticket is admitted.
                    let now = self.pause_traffic();
                    charged_reply_bytes = charged_reply_bytes
                        .saturating_add(self.charge_partial_input(now.received, true));
                    let used = now.since(*mark);
                    *mark = now;
                    // The ticket carries what the drain moved beyond the late
                    // replies already charged to their dispatches.
                    let ticket_cost = WorkCost {
                        cleanup_bytes: used.total().saturating_sub(charged_reply_bytes),
                        ..WorkCost::default()
                    };
                    self.complete_cleanup(ticket, ticket_cost);
                    ledger.spend(0, ticket_cost.cleanup_bytes, 0);
                    add_cost(cleanup, &ticket_cost);
                }
                // Refused: the connection stays paused.
                Err(_) => self.cleanup_refused(CleanupAction::ConsumeFinalControlReply),
            }
        }
        let Some(handle) = self.handle else {
            return;
        };
        if self.cleanup_failed
            || !self.inflight.is_empty()
            || self.connection_ended()
            || self.engine.as_ref().is_none_or(Engine::is_poisoned)
        {
            // Not every reply was collected, or the drain ended the
            // connection at its bound: the channel is retired instead.
            return;
        }
        match self
            .authority
            .admit_cleanup(self.slice.id, CleanupAction::CloseOwnedHandle)
        {
            Ok(ticket) => {
                let budget = ledger.budget(&ticket, &*clock, settle_wait);
                let mut close = WorkCost::default();
                // Sent only while the ticket is live and can pay for it.
                if budget.calls >= 1
                    && budget.bytes >= CLEANUP_MESSAGE_BYTES
                    && Instant::now() < budget.deadline
                {
                    self.bound_cleanup(*mark, budget.bytes, false);
                    close.cleanup_calls = 1;
                    if let Some(engine) = self.engine.as_mut()
                        && let Ok(id) = engine.close(handle, budget.deadline).await
                    {
                        self.handle = None;
                        lock(&self.stats).close_sent = true;
                        // Await exactly the CLOSE's STATUS, within the same
                        // allowance; a silent server is retired next.
                        if let Some(engine) = self.engine.as_mut()
                            && let Ok(Ok(reply)) =
                                timeout_at(budget.deadline, engine.next_reply()).await
                            && reply.id == id
                            && let Ok(status) =
                                wire::read_status(&reply.payload, &self.shared.config.protocol)
                        {
                            lock(&self.stats).close_status = Some(status.code);
                        }
                    }
                } else {
                    // Short: nothing is sent and the connection stays paused.
                    self.cleanup_short(CleanupAction::CloseOwnedHandle);
                }
                let now = self.pause_traffic();
                let used = now.since(*mark);
                *mark = now;
                close.cleanup_bytes = used.total();
                self.complete_cleanup(ticket, close);
                ledger.spend(close.cleanup_calls, used.total(), 0);
                add_cost(cleanup, &close);
            }
            // Refused: the connection stays paused.
            Err(_) => self.cleanup_refused(CleanupAction::CloseOwnedHandle),
        }
    }

    /// Retire the browse channel and end the connection under one
    /// `CloseOwnedChannel` ticket. Its calls pay, in order: EOF (R1: only a
    /// server-initiated CLOSE is visible), DISCONNECT, then a forced CLOSE
    /// when the server stays silent; no message is sent after the ticket's
    /// deadline. Without a ticket, or short of its allowance, nothing is sent
    /// and the socket is killed locally; a connection that already ended at a
    /// bound is killed locally without asking for one.
    async fn close_connection(
        &mut self,
        ledger: &mut CleanupLedger,
        cleanup: &mut WorkCost,
        mark: &mut Traffic,
    ) -> (Option<ExitWatch>, u64) {
        let engine = self.engine.take();
        if let Some(engine) = &engine {
            lock(&self.stats).engine = Some(engine.stats());
        }
        if self.connection.is_none() {
            drop(engine);
            return (None, 0);
        }
        let clock = Arc::clone(&self.shared.clock);
        let transport = self.shared.config.transport;
        let mut disconnect = None;
        let mut charged = None;
        let admitted = if self.cleanup_failed || self.connection_ended() {
            // Nothing can be sent on it: no retirement message, no
            // DISCONNECT, so no ticket either; it stays paused until killed.
            None
        } else {
            Some(
                self.authority
                    .admit_cleanup(self.slice.id, CleanupAction::CloseOwnedChannel),
            )
        };
        match admitted {
            None => drop(engine),
            Some(Ok(ticket)) => {
                let budget = ledger.budget(
                    &ticket,
                    &*clock,
                    transport.retire_wait + transport.disconnect_grace,
                );
                // Messages this allowance can pay for: each needs its call
                // and its share of the bytes. The stream holds every byte,
                // automatic replies included, to the ticket's allowance. An
                // allowance already past its deadline pays for nothing, so
                // the stream stays paused rather than reopening late.
                let messages = if Instant::now() >= budget.deadline {
                    0
                } else {
                    budget
                        .calls
                        .min(budget.bytes / CLEANUP_MESSAGE_BYTES)
                        .min(3)
                };
                if messages == 0 {
                    // Short: nothing is sent and the connection stays paused.
                    self.cleanup_short(CleanupAction::CloseOwnedChannel);
                } else {
                    self.bound_cleanup(*mark, budget.bytes, false);
                }
                let mut used_messages = 0;
                match engine {
                    Some(engine) if !engine.is_poisoned() && messages > 0 => {
                        let mut engine = engine;
                        engine.abandon_handles();
                        // EOF, and a forced CLOSE only when a third message
                        // remains for DISCONNECT.
                        let channel_messages = if messages >= 3 { 2 } else { 1 };
                        let wait = (Instant::now() + transport.retire_wait).min(budget.deadline);
                        let retired = engine.retire(wait, budget.deadline, channel_messages).await;
                        used_messages = retired.messages;
                        lock(&self.stats).retired = Some(retired);
                    }
                    // A poisoned channel is not read again, and dropping it
                    // also unblocks a russh session loop waiting on its full
                    // queue (R2); it ends with the connection.
                    other => drop(other),
                }
                let now = Instant::now();
                if used_messages < messages && now < budget.deadline {
                    disconnect = Some((now + transport.disconnect_grace).min(budget.deadline));
                    used_messages += 1;
                }
                charged = Some((ticket, used_messages));
            }
            // Refused: the connection stays paused until killed.
            Some(Err(_)) => {
                self.cleanup_refused(CleanupAction::CloseOwnedChannel);
                drop(engine);
            }
        }
        lock(&self.stats).disconnect_sent = disconnect.is_some();
        let Some(connection) = self.connection.take() else {
            return (None, 0);
        };
        // `close` pauses before it kills the socket: these counts are final.
        let closed = connection.close(disconnect).await;
        let now = Traffic {
            sent: closed.bytes_out,
            received: closed.bytes_in,
        };
        let used = now.since(*mark);
        *mark = now;
        if let Some((ticket, calls)) = charged {
            let channel = WorkCost {
                cleanup_calls: calls,
                cleanup_bytes: used.total(),
                ..WorkCost::default()
            };
            self.complete_cleanup(ticket, channel);
            ledger.spend(calls, used.total(), 0);
            add_cost(cleanup, &channel);
        } else if used.total() > 0 {
            // Without a live ticket the connection was paused, so nothing
            // should have moved; whatever did is still cleanup cost, settled
            // with the operation rather than dropped.
            let unticketed = WorkCost {
                cleanup_bytes: used.total(),
                ..WorkCost::default()
            };
            ledger.spend(0, used.total(), 0);
            add_cost(cleanup, &unticketed);
        }
        (closed.unexited, closed.bytes_in)
    }

    /// Wait (no I/O) for the operation's unexited tasks under one
    /// `JoinOwnedTask` ticket; what still runs afterwards stays paid.
    async fn join_tasks(
        &mut self,
        ledger: &mut CleanupLedger,
        watches: Vec<ExitWatch>,
    ) -> Vec<ExitWatch> {
        let unexited: Vec<ExitWatch> = watches
            .into_iter()
            .filter(|watch| !watch.exited())
            .collect();
        if unexited.is_empty() {
            return unexited;
        }
        let clock = Arc::clone(&self.shared.clock);
        match self
            .authority
            .admit_cleanup(self.slice.id, CleanupAction::JoinOwnedTask)
        {
            Ok(ticket) => {
                let budget =
                    ledger.budget(&ticket, &*clock, self.shared.config.transport.join_grace);
                let joined = unexited.len().min(budget.tasks as usize);
                for watch in unexited.iter().take(joined) {
                    let _ = timeout_at(budget.deadline, watch.wait()).await;
                }
                if joined < unexited.len() {
                    self.cleanup_short(CleanupAction::JoinOwnedTask);
                }
                self.complete_cleanup(ticket, WorkCost::default());
                ledger.spend(0, 0, u32::try_from(joined).unwrap_or(u32::MAX));
            }
            Err(_) => self.cleanup_refused(CleanupAction::JoinOwnedTask),
        }
        unexited
            .into_iter()
            .filter(|watch| !watch.exited())
            .collect()
    }
}

impl<S: SftpBindingSource, T: SftpTransport> NamespaceOperation for SftpOperation<S, T> {
    type Continuation = SftpNoContinuation;
    type Stop = SftpStop;

    fn stop_handle(&self) -> SftpStop {
        self.stop.clone()
    }

    async fn next(&mut self, demand: BatchDemand) -> DriverStep {
        if let Some(terminal) = &self.terminal {
            return terminal.step();
        }
        let now = self.now();
        let previous = self.backpressure_deadline.take();
        if previous.is_some_and(|previous| now > previous) && self.connection.is_some() {
            // The consumer came back after the backpressure window: an SFTP
            // handle is not held open for scrolling (design §6.2).
            return self.fail(limit(BrowserLimitReason::Backpressure));
        }
        if demand.entries == 0 || demand.retained_bytes == 0 {
            return self.fail(limit(BrowserLimitReason::Entries));
        }
        let step = if matches!(self.work, Work::Listing) {
            self.next_listing(demand).await
        } else {
            self.next_probe().await
        };
        if matches!(&step, DriverStep::Batch(_)) {
            self.backpressure_deadline = Some(crate::workspace_browser::policy::after(
                self.now(),
                demand.backpressure_budget,
            ));
        }
        step
    }

    async fn finish(mut self, reason: FinishReason) -> DriverSettlement<SftpNoContinuation> {
        let capability = match &reason {
            FinishReason::Failed(failure) => failure.qualification_reason.map(|reason| {
                let qualification = crate::workspace_browser::wire::BrowserQualification {
                    client: crate::workspace_browser::wire::BrowserQualificationState::Supported,
                    server: crate::workspace_browser::wire::BrowserQualificationState::NotQualified,
                    configuration:
                        crate::workspace_browser::wire::BrowserQualificationState::Supported,
                    application:
                        crate::workspace_browser::wire::BrowserQualificationState::NotQualified,
                    reason: Some(reason),
                };
                crate::workspace_browser::contract::CapabilityFinding {
                    enumeration: qualification.clone(),
                    completion: qualification,
                }
            }),
            _ => None,
        };
        let clock = Arc::clone(&self.shared.clock);
        let mut ledger = CleanupLedger::new(&self.slice.cleanup, &*clock);
        let mut cleanup = WorkCost::default();
        // Pause until cleanup admission. In-flight replies, even partial
        // frames, keep their original dispatch payment; cleanup tickets pay
        // only additional traffic.
        let mut mark = self.pause_traffic();
        self.charge_partial_input(mark.received, false);
        self.cost.source_bytes = self
            .cost
            .source_bytes
            .saturating_add(mark.received.saturating_sub(self.network_accounted));
        self.network_accounted = mark.received;
        self.settle_protocol(&mut ledger, &mut cleanup, &mut mark)
            .await;

        // Dispatches whose replies were never collected complete once, with
        // the fixed cost they were charged when sent.
        let abandon = match &reason {
            FinishReason::Failed(failure) => failure.clone(),
            FinishReason::Stopped(_) => refusal(BrowserErrorCode::Cancelled),
            FinishReason::Partial { reason, .. } => limit(*reason),
            FinishReason::End => refusal(BrowserErrorCode::Cancelled),
        };
        for (_, (ticket, mut outcome)) in std::mem::take(&mut self.deliveries) {
            outcome.result = Err(abandon.clone());
            let _ = self.authority.complete_request(ticket, outcome);
        }
        let abandoned: Vec<InFlight> = std::mem::take(&mut self.inflight);
        lock(&self.stats).abandoned_requests += abandoned.len() as u64;
        for inflight in abandoned {
            self.authority.complete_request(
                inflight.ticket,
                RequestOutcome {
                    completed_at: clock.now(),
                    result: Err(abandon.clone()),
                    cost: inflight.fixed,
                },
            );
        }

        let (session, network_bytes) = self
            .close_connection(&mut ledger, &mut cleanup, &mut mark)
            .await;
        // Vault-static material is dropped (zeroized) here, at the latest.
        drop(self.grant.take());
        let mut watches = std::mem::take(&mut self.pending);
        watches.extend(session);
        let unexited = self.join_tasks(&mut ledger, watches).await;
        let reservations = self.reservations.take();
        let remainder: Option<Box<dyn RetainedOwnership>> = if unexited.is_empty() {
            drop(reservations);
            None
        } else {
            // The connection permit stays paid until every such work exits.
            let owners = reservations
                .into_iter()
                .map(|reservations| {
                    Box::new(park_until_all_exit(&unexited, reservations))
                        as Box<dyn RetainedOwnership>
                })
                .collect();
            Some(Box::new(OperationRemainder::new(unexited, owners)))
        };
        {
            let mut stats = lock(&self.stats);
            stats.transport_exited = Some(remainder.is_none());
            stats.source_bytes = network_bytes;
        }

        let mut total = self.preparation_cost;
        add_cost(&mut total, &self.cost);
        add_cost(&mut total, &cleanup);
        // Source outcomes and cleanup now use disjoint socket-layer counts;
        // network_bytes is a diagnostic total, never an extra source debit.
        let has_unfinished = remainder.is_some();
        let remainder = crate::workspace_browser::contract::combine_owners(
            remainder,
            (self.retained.get() > 0)
                .then(|| Box::new(Arc::clone(&self.retained)) as Box<dyn RetainedOwnership>),
        );
        let live = remainder
            .as_ref()
            .map_or(LiveResources::default(), |owner| owner.live_resources());
        let facts = SettlementFacts {
            omissions: OmissionCounts {
                unrepresentable: lock(&self.stats).unrepresentable,
                ..OmissionCounts::default()
            },
            capability,
            enumeration: self.end.clone(),
            projection: ProjectionSettlement::Pending,
            resources: if has_unfinished {
                ResourceSettlement::Quarantined
            } else if remainder.is_some() {
                ResourceSettlement::TransferredToObservation
            } else {
                ResourceSettlement::Released
            },
            live,
            cost: total,
        };
        let settlement = crate::workspace_browser::contract::Settlement {
            operation: self.slice.id,
            facts,
            remaining: remainder,
        };
        DriverSettlement {
            settlement,
            continuation: None,
        }
    }
}
