//! One finite SFTP operation: connect, browse-channel protocol work, and
//! settlement. Owns its protocol state exclusively; the cloned stop handle
//! never borrows it. `next` stops issuing as soon as a stop is observed and
//! returns `Stopped`; `finish` then collects every dispatched reply, CLOSEs
//! the handle, awaits its STATUS, retires the channel and joins the session
//! task under the Slice's separate cleanup allowance.
//!
//! Each physical request carries its own DispatchTicket; a reply is
//! published only after `complete_request` returns Observed, with exactly
//! that dispatch's evidence (a batch never spans two READDIR replies).

use std::collections::{BTreeMap, VecDeque};
use std::mem::size_of;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::time::{Instant, sleep_until, timeout_at};

use super::super::super::contract::{
    AccessAction, BatchDemand, BrowserFailure, CleanupAction, CompletenessBasis,
    CompletionDecision, CompletionSignal, DirectoryObservation, DispatchTicket, DriverSettlement,
    DriverStep, EnumerationEndEvidence, FinishReason, LiveResources, NameBindingProbe,
    NameBindingProbeResult, NamespaceOperation, NativeBatch, NativeEntry, NativeScope,
    ObservationEvidence, ObservationInterval, OmissionCounts, OperationAuthority, OperationSlice,
    PageConsistency, PreparedOperation, ProbeFinding, ProjectionSettlement, RawKey, RawName,
    RequestIntent, RequestOutcome, ResourceSettlement, RetainedOwnership, SettlementFacts, Tick,
    WorkCost,
};
use super::super::super::wire::{
    BrowserComparator, BrowserEntryKind, BrowserErrorCode, BrowserFacet, BrowserLimitReason,
    BrowserModifiedTime, BrowserTimePrecision, MAX_BROWSER_RAW_NAME_BYTES,
};
use super::account::{BatchPayment, ExitWatch, JointOwnership, OperationRemainder, RetainedBytes};
use super::credential::SftpGrant;
use super::engine::{Engine, EngineError, EngineStats, HandleRef, Op, Reply, Retired};
use super::transport::{ConnectRequest, REKEY_SAFE_BYTES, SftpConnection, SftpTransport};
use super::trust::HostKeyDecision;
use super::wire::{self, Attrs};
use super::{
    DriverShared, SftpBindingSource, SftpNoContinuation, SftpStop, instant_at, limit, refusal,
};

/// Bytes a handshake (version, key exchange, authentication) may deliver;
/// a reservation for the Authenticate dispatch, not a protocol bound.
const HANDSHAKE_INPUT_BYTES: u64 = 64 * 1024;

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

fn entry_bytes(entry: &NativeEntry) -> u64 {
    (size_of::<NativeEntry>() + entry.key.name.bytes().len()) as u64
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
        code: BrowserErrorCode::Protocol,
        limiting_axis: Some(BrowserLimitReason::ProtocolInput),
    }
}

fn expired() -> BrowserFailure {
    BrowserFailure {
        code: BrowserErrorCode::OperationExpired,
        limiting_axis: Some(BrowserLimitReason::Deadline),
    }
}

/// An engine error as a Browser failure; a channel that ended because of a
/// transport fault (e.g. a refused rekey) reports that fault.
fn engine_failure(error: &EngineError, fault: Option<BrowserFailure>) -> BrowserFailure {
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
    pub max_out_of_order: usize,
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
    pub retired: Option<Retired>,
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

/// Decoded entries of one Observed READDIR reply, delivered in cuts that
/// fit each demand; every cut carries that reply's evidence.
struct ReadyReply {
    evidence: ObservationEvidence,
    entries: VecDeque<NativeEntry>,
    omissions: OmissionCounts,
    bytes: u64,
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
    connect_attempted: bool,
    pending: Vec<ExitWatch>,
    handle: Option<HandleRef>,
    opened_at: Option<Tick>,
    inflight: Vec<InFlight>,
    arrived: BTreeMap<u64, Arrived>,
    next_seq: u64,
    deliver_seq: u64,
    ready: VecDeque<ReadyReply>,
    ready_bytes: u64,
    ready_probes: VecDeque<NameBindingProbeResult>,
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
            connect_attempted: false,
            pending: Vec::new(),
            handle: None,
            opened_at: None,
            inflight: Vec::new(),
            arrived: BTreeMap::new(),
            next_seq: 0,
            deliver_seq: 0,
            ready: VecDeque::new(),
            ready_bytes: 0,
            ready_probes: VecDeque::new(),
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

    fn fail(&mut self, failure: BrowserFailure) -> DriverStep {
        self.terminate(Terminal::Failed(failure))
    }

    fn reply_budget(&self) -> u64 {
        u64::from(self.shared.config.protocol.max_packet) + 4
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
    /// Authenticate dispatch.
    async fn establish(&mut self) -> Result<(), BrowserFailure> {
        let intent = RequestIntent {
            action: AccessAction::Authenticate,
            scope: self.slice.scope.clone(),
            attempt: 0,
            requested_deadline: self.slice.deadline,
            reserved_input_bytes: HANDSHAKE_INPUT_BYTES,
        };
        let ticket = self.authority.admit_request(&self.slice, intent)?;
        self.connect_attempted = true;
        let deadline = self.deadline();
        let Some(grant) = self.grant.as_ref() else {
            return Err(refusal(BrowserErrorCode::Protocol));
        };
        let shared = Arc::clone(&self.shared);
        let binding = grant.binding.clone();
        let result = shared
            .transport
            .connect(ConnectRequest {
                grant,
                limits: &shared.config.transport,
                deadline,
                stop: &self.stop,
            })
            .await;
        let mut cost = WorkCost {
            logical_requests: 1,
            physical_attempts: 1,
            ..WorkCost::default()
        };
        let outcome: Result<(), BrowserFailure> = match result {
            Ok(mut connection) => {
                if let Some(observed) = connection.observed_host_key() {
                    shared
                        .source
                        .report_host_key(&binding, observed, HostKeyDecision::Matched);
                }
                lock(&self.stats).host_key = Some(HostKeyDecision::Matched);
                cost.authentications = 1;
                let opened = tokio::select! {
                    biased;
                    () = self.stop.stopped() => Err(refusal(BrowserErrorCode::Cancelled)),
                    () = sleep_until(deadline) => Err(expired()),
                    opened = Self::open_channel(&mut connection, shared.config.protocol, deadline) => opened,
                };
                cost.source_bytes = connection.source_bytes();
                self.connection = Some(connection);
                opened.map(|engine| {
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
                    cost.authentications = 1;
                }
                cost.source_bytes = failure.source_bytes;
                self.pending.extend(failure.pending);
                Err(failure.failure)
            }
        };
        add_cost(&mut self.cost, &cost);
        let decision = self.decide(
            ticket,
            RequestOutcome {
                completed_at: self.now(),
                result: outcome.clone(),
                cost,
            },
        );
        outcome?;
        match decision {
            Decision::Observed(_) => Ok(()),
            Decision::Refused(failure) => Err(failure),
        }
    }

    fn can_issue(&self) -> Result<(), BrowserFailure> {
        let limits = &self.slice.limits;
        let source_bytes = self
            .connection
            .as_ref()
            .map_or(0, |connection| connection.source_bytes());
        if self.cost.logical_requests >= limits.logical_requests
            || self.cost.physical_attempts >= limits.physical_attempts
        {
            return Err(limit(BrowserLimitReason::Requests));
        }
        if source_bytes >= limits.source_bytes.min(REKEY_SAFE_BYTES) {
            return Err(limit(BrowserLimitReason::Bytes));
        }
        let held = self.retained.get() + self.ready_bytes;
        let inflight = (self.inflight.len() as u64 + 1) * self.reply_budget();
        if held + inflight > limits.retained_bytes {
            return Err(limit(BrowserLimitReason::Bytes));
        }
        Ok(())
    }

    /// Dispatch one request under a fresh ticket. Sends are bounded by the
    /// operation deadline and never raced with stop (a half-sent frame would
    /// poison the channel).
    async fn dispatch(
        &mut self,
        kind: InFlightKind,
        op: Op,
        handle: Option<HandleRef>,
        path: Option<Vec<u8>>,
        action: AccessAction,
        scope: NativeScope,
    ) -> Result<(), BrowserFailure> {
        let intent = RequestIntent {
            action,
            scope,
            attempt: 0,
            requested_deadline: self.slice.deadline,
            reserved_input_bytes: self.reply_budget(),
        };
        let ticket = self.authority.admit_request(&self.slice, intent)?;
        let deadline = self.deadline();
        let Some(engine) = self.engine.as_mut() else {
            return Err(refusal(BrowserErrorCode::Protocol));
        };
        match engine.send(op, handle, path.as_deref(), deadline).await {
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
                });
                let mut stats = lock(&self.stats);
                stats.max_inflight = stats.max_inflight.max(self.inflight.len());
                match kind {
                    InFlightKind::ReadDir { read_ahead } => {
                        stats.readdir_requests += 1;
                        stats.read_ahead_requests += u64::from(read_ahead);
                    }
                    InFlightKind::Probe(_) => stats.probe_requests += 1,
                    InFlightKind::OpenDir => {}
                }
                Ok(())
            }
            Err(error) => {
                let failure = self.engine_failure(&error);
                let cost = WorkCost {
                    logical_requests: 1,
                    physical_attempts: 1,
                    ..WorkCost::default()
                };
                add_cost(&mut self.cost, &cost);
                self.decide(
                    ticket,
                    RequestOutcome {
                        completed_at: self.now(),
                        result: Err(failure.clone()),
                        cost,
                    },
                );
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
        let cost = WorkCost {
            logical_requests: 1,
            physical_attempts: 1,
            read_ahead: u64::from(matches!(
                inflight.kind,
                InFlightKind::ReadDir { read_ahead: true }
            )),
            source_bytes: reply.frame_bytes,
            decoded_bytes: reply.payload.len() as u64,
            ..WorkCost::default()
        };
        add_cost(&mut self.cost, &cost);
        let decision = self.decide(
            inflight.ticket,
            RequestOutcome {
                completed_at: self.now(),
                result,
                cost,
            },
        );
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
        self.arrived.insert(
            inflight.seq,
            Arrived {
                reply,
                decision,
                kind: inflight.kind,
            },
        );
        {
            let mut stats = lock(&self.stats);
            stats.max_out_of_order = stats.max_out_of_order.max(self.arrived.len());
        }
        self.deliver_in_order();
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
                _ => self.deliver_listing(&arrived.reply, evidence),
            }
        }
    }

    fn deliver_listing(&mut self, reply: &Reply, evidence: ObservationEvidence) {
        match reply.kind {
            wire::FXP_NAME => {
                let max_name = self
                    .shared
                    .config
                    .max_name_bytes
                    .min(MAX_BROWSER_RAW_NAME_BYTES);
                let mut entries = VecDeque::new();
                let mut omissions = OmissionCounts::default();
                let mut dots = 0u64;
                let mut bytes = 0u64;
                let decoded =
                    wire::visit_names(&reply.payload, &self.shared.config.protocol, |entry| {
                        if entry.filename == b"." || entry.filename == b".." {
                            dots += 1;
                            return;
                        }
                        if !single_component(entry.filename) || entry.filename.len() > max_name {
                            // Cannot be addressed as one child name: counted,
                            // never truncated or re-spelled.
                            omissions.unrepresentable += 1;
                            return;
                        }
                        match RawName::new(entry.filename.to_vec(), max_name) {
                            Ok(name) => {
                                let entry = native_entry(name, &entry.attrs);
                                bytes += entry_bytes(&entry);
                                entries.push_back(entry);
                            }
                            Err(_) => omissions.unrepresentable += 1,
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
                self.ready_bytes += bytes;
                self.ready.push_back(ReadyReply {
                    evidence,
                    entries,
                    omissions,
                    bytes,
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
        while self
            .ready
            .front()
            .is_some_and(|ready| ready.entries.is_empty())
        {
            self.ready.pop_front();
        }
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
        let bytes = (size_of::<NativeBatch>() + take * size_of::<NativeEntry>()) as u64 + names;
        if self.retained.get() + bytes > limits.retained_bytes {
            return Some(Err(limit(BrowserLimitReason::Bytes)));
        }
        let entries: Vec<NativeEntry> = front.entries.drain(..take).collect();
        let released: u64 = entries.iter().map(entry_bytes).sum();
        front.bytes = front.bytes.saturating_sub(released);
        self.ready_bytes = self.ready_bytes.saturating_sub(released);
        {
            let mut stats = lock(&self.stats);
            stats.delivered_entries += entries.len() as u64;
            stats.batches += 1;
        }
        Some(Ok(NativeBatch {
            entries,
            scope: NativeScope::Directory,
            evidence: front.evidence.clone(),
            basis: CompletenessBasis::ServerReported,
            omissions: std::mem::take(&mut front.omissions),
            // SFTP v3 has no object identity: a same-name directory
            // replacement is undetectable. OPENDIR resolved it as a directory.
            directory: DirectoryObservation::Unchanged,
            ownership: Box::new(BatchPayment::new(bytes, Arc::clone(&self.retained))),
        }))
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
            all_dispatched_results_processed: self.inflight.is_empty() && self.arrived.is_empty(),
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
                    && self.inflight.len() < self.shared.config.protocol.readahead as usize
                    && self.can_issue().is_ok()
                {
                    let read_ahead = !self.inflight.is_empty();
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
        loop {
            if self.stop.is_stopped() {
                return self.terminate(Terminal::Stopped);
            }
            if let Some(result) = self.ready_probes.pop_front() {
                self.probes_delivered += 1;
                return DriverStep::Probe(result);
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
                && self.inflight.len() < self.shared.config.protocol.readahead as usize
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

    fn cleanup_refused(&self, action: CleanupAction) {
        lock(&self.stats).cleanup_refused.push(action);
    }

    /// Collect every dispatched reply (their tickets complete with the late
    /// cost), then CLOSE the handle and await its STATUS: under cleanup
    /// tickets, until the cleanup deadline.
    async fn settle_protocol(&mut self, cleanup_by: Instant, cost: &mut WorkCost) {
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        if engine.is_poisoned() {
            return;
        }
        let drain_by = (Instant::now() + self.shared.config.transport.settle_wait).min(cleanup_by);
        if !self.inflight.is_empty() {
            match self
                .authority
                .admit_cleanup(self.slice.id, CleanupAction::ConsumeFinalControlReply)
            {
                Ok(ticket) => {
                    let mut drained = WorkCost::default();
                    while !self.inflight.is_empty() {
                        let Some(engine) = self.engine.as_mut() else {
                            break;
                        };
                        let Ok(Ok(reply)) = timeout_at(drain_by, engine.next_reply()).await else {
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
                        let late = WorkCost {
                            logical_requests: 1,
                            physical_attempts: 1,
                            late_bytes: reply.frame_bytes,
                            ..WorkCost::default()
                        };
                        add_cost(&mut drained, &late);
                        lock(&self.stats).late_replies += 1;
                        // Completed for accounting only: nothing is published.
                        self.authority.complete_request(
                            inflight.ticket,
                            RequestOutcome {
                                completed_at: self.now(),
                                result: Ok(()),
                                cost: late,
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
                    let _ = self.authority.complete_cleanup(
                        ticket,
                        WorkCost {
                            late_bytes: drained.late_bytes,
                            ..WorkCost::default()
                        },
                    );
                    add_cost(cost, &drained);
                }
                Err(_) => self.cleanup_refused(CleanupAction::ConsumeFinalControlReply),
            }
        }
        let Some(handle) = self.handle else {
            return;
        };
        if !self.inflight.is_empty() {
            return;
        }
        match self
            .authority
            .admit_cleanup(self.slice.id, CleanupAction::CloseOwnedHandle)
        {
            Ok(ticket) => {
                let Some(engine) = self.engine.as_mut() else {
                    return;
                };
                let sent_before = engine.stats().bytes_out;
                let mut close = WorkCost {
                    cleanup_calls: 1,
                    ..WorkCost::default()
                };
                if let Ok(id) = engine.close(handle, drain_by).await {
                    self.handle = None;
                    lock(&self.stats).close_sent = true;
                    // Await exactly the CLOSE's STATUS, within the same
                    // settle wait; a silent server is retired next.
                    if let Ok(Ok(reply)) = timeout_at(drain_by, engine.next_reply()).await
                        && reply.id == id
                        && let Ok(status) =
                            wire::read_status(&reply.payload, &self.shared.config.protocol)
                    {
                        lock(&self.stats).close_status = Some(status.code);
                        close.late_bytes = reply.frame_bytes;
                    }
                }
                close.cleanup_bytes = engine.stats().bytes_out - sent_before;
                let _ = self.authority.complete_cleanup(ticket, close);
                add_cost(cost, &close);
            }
            Err(_) => self.cleanup_refused(CleanupAction::CloseOwnedHandle),
        }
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
        let previous = self
            .backpressure_deadline
            .replace(demand.backpressure_deadline);
        if previous.is_some_and(|previous| now > previous) && self.connection.is_some() {
            // The consumer came back after the backpressure window: an SFTP
            // handle is not held open for scrolling (design §6.2).
            return self.fail(limit(BrowserLimitReason::Backpressure));
        }
        if demand.entries == 0 || demand.retained_bytes == 0 {
            return self.fail(limit(BrowserLimitReason::Entries));
        }
        if matches!(self.work, Work::Listing) {
            self.next_listing(demand).await
        } else {
            self.next_probe().await
        }
    }

    async fn finish(mut self, reason: FinishReason) -> DriverSettlement<SftpNoContinuation> {
        let clock = Arc::clone(&self.shared.clock);
        let cleanup_by = instant_at(&*clock, self.slice.cleanup.deadline);
        let mut cleanup = WorkCost::default();
        self.settle_protocol(cleanup_by, &mut cleanup).await;

        // Dispatches whose replies were never collected still complete once.
        let abandon = match &reason {
            FinishReason::Failed(failure) => failure.clone(),
            FinishReason::Stopped(_) => refusal(BrowserErrorCode::Cancelled),
            FinishReason::Partial { reason, .. } => limit(*reason),
            FinishReason::End => refusal(BrowserErrorCode::Cancelled),
        };
        let abandoned: Vec<InFlight> = std::mem::take(&mut self.inflight);
        lock(&self.stats).abandoned_requests += abandoned.len() as u64;
        for inflight in abandoned {
            self.authority.complete_request(
                inflight.ticket,
                RequestOutcome {
                    completed_at: clock.now(),
                    result: Err(abandon.clone()),
                    cost: WorkCost::default(),
                },
            );
        }

        // Retire the browse channel: EOF first (R1), forced CLOSE only if
        // the server stays silent. A poisoned channel is not read again: it
        // ends with the connection. Without a cleanup ticket no SSH message
        // is sent at all; the connection is then ended locally below.
        let mut graceful = false;
        if let Some(mut engine) = self.engine.take() {
            let stats = engine.stats();
            lock(&self.stats).engine = Some(stats);
            match self
                .authority
                .admit_cleanup(self.slice.id, CleanupAction::CloseOwnedChannel)
            {
                Ok(ticket) if engine.is_poisoned() => {
                    // Dropping the channel also unblocks a russh session
                    // loop that waits on this channel's full queue (R2).
                    drop(engine);
                    let channel = WorkCost {
                        cleanup_calls: 1,
                        ..WorkCost::default()
                    };
                    let _ = self.authority.complete_cleanup(ticket, channel);
                    add_cost(&mut cleanup, &channel);
                    graceful = true;
                }
                Ok(ticket) => {
                    engine.abandon_handles();
                    let wait =
                        (Instant::now() + self.shared.config.transport.retire_wait).min(cleanup_by);
                    let retired = engine.retire(wait, cleanup_by.max(wait)).await;
                    let channel = WorkCost {
                        cleanup_calls: 1 + u64::from(retired.forced_close_sent),
                        late_bytes: retired.late_bytes,
                        ..WorkCost::default()
                    };
                    let _ = self.authority.complete_cleanup(ticket, channel);
                    add_cost(&mut cleanup, &channel);
                    lock(&self.stats).retired = Some(retired);
                    graceful = true;
                }
                Err(_) => {
                    self.cleanup_refused(CleanupAction::CloseOwnedChannel);
                    drop(engine);
                }
            }
        }

        // End the connection and join its session task (actual exit only).
        let mut watches = std::mem::take(&mut self.pending);
        let mut network_bytes = 0;
        if let Some(connection) = self.connection.take() {
            network_bytes = connection.source_bytes();
            if let Some(watch) = connection.close(graceful, cleanup_by).await {
                watches.push(watch);
            }
        }
        // Vault-static material is dropped (zeroized) here, at the latest.
        drop(self.grant.take());
        let unexited: Vec<ExitWatch> = watches
            .into_iter()
            .filter(|watch| !watch.exited())
            .collect();
        let reservations = self.reservations.take();
        let remainder: Option<Box<dyn RetainedOwnership>> = if unexited.is_empty() {
            drop(reservations);
            None
        } else {
            // The connection permit stays paid until that work exits.
            if let Some(reservations) = reservations {
                unexited[0].park(reservations);
            }
            Some(Box::new(OperationRemainder::new(unexited, Vec::new())))
        };
        {
            let mut stats = lock(&self.stats);
            stats.transport_exited = Some(remainder.is_none());
            stats.source_bytes = network_bytes;
        }

        let mut total = self.preparation_cost;
        add_cost(&mut total, &self.cost);
        add_cost(&mut total, &cleanup);
        // Settlement counts network bytes (SSH framing included); dispatch
        // outcomes counted the SFTP frames they carried.
        total.source_bytes = total.source_bytes.max(network_bytes);
        let live = remainder
            .as_ref()
            .map_or(LiveResources::default(), |owner| owner.live_resources());
        let facts = SettlementFacts {
            enumeration: self.end.clone(),
            projection: ProjectionSettlement::Pending,
            resources: if remainder.is_some() {
                ResourceSettlement::Quarantined
            } else {
                ResourceSettlement::Released
            },
            live,
            cost: total,
        };
        let mut settlement = self.authority.settle_operation(self.slice.id, facts);
        settlement.remaining = match (settlement.remaining.take(), remainder) {
            (None, ours) => ours,
            (theirs, None) => theirs,
            (Some(theirs), Some(ours)) => Some(Box::new(JointOwnership(theirs, ours))),
        };
        DriverSettlement {
            settlement,
            continuation: None,
        }
    }
}
