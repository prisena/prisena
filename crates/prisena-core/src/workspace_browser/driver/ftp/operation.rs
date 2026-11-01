//! One finite FTPS listing operation over the frozen Driver contract.
//!
//! ```text
//! Ready ──next──► resolve host, control: TCP, TLS, PBSZ/PROT, USER/PASS, FEAT   (Authenticate)
//!       └───────► EPSV/PASV, data connect, MLSD, 150 ∥ data TLS          (one MLSD ticket)
//! Streaming ─next─► bounded window ──► Batch                            (non-consuming delivery fence)
//!            └────► data end + completion reply ──► End | Failed
//!            └────► Slice entry/byte limit ──► Batch (entries within it) ──► Failed(Limit)
//! stop / Slice wall ──► close data ──► Stopped | OperationExpired (nothing more is published)
//! finish: ABOR + NOOP sentinel | sentinel | QUIT | retire ──► join resolver ──► settle
//! ```
//!
//! One MLSD dispatch spans all windows; intermediate delivery fences do not
//! consume its ticket. The terminal result completes it once.
//! Stop and the Slice wall are checked before every new dispatch, before
//! lines that already arrived are parsed and again before a window is
//! published, so no batch follows a stop, expiry or revocation. A window cut
//! by the Slice's entry or byte limit still publishes the entries read within
//! that limit, then fails with it. A window whose transfer failed (an
//! unauthenticated end, a failure reply, a missing completion) publishes
//! nothing: a conservative choice, since the failure says nothing about how
//! far that window's lines can be trusted to describe the listing. Only the
//! final request outcome reports the MLSD request, data-connection attempt and
//! cumulative actual bytes/entries from every window. The
//! control connection is never reused: every operation opens, settles and
//! closes its own pair.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::task::JoinHandle;

use super::control::{CleanupBudget, ControlFacts, ControlSession, EstablishRecord};
use super::evidence::{self, LegalEnd};
use super::failure::{AuthorityRefusal, FtpDetail, FtpError, FtpStep};
use super::mlsd::ParseCounters;
use super::stop::{FtpStop, Guard};
use super::transfer::{
    AbortFacts, ControlPhase, ListingCommand, ListingTransfer, TransferFacts, WindowCaps,
    WindowEnd, open_listing, send_abort, sentinel,
};
use super::{
    FtpContinuation, FtpGrant, FtpQualificationFinding, ResolveFn, RootProbe, Shared, tls,
};
use crate::workspace_browser::contract::{
    AccessAction, BatchDemand, BrowserFailure, CleanupAction, CleanupTicket, CompletenessBasis,
    CompletionDecision, CompletionSignal, DirectoryObservation, DispatchTicket, DriverSettlement,
    DriverStep, EnumerationEndEvidence, FinishReason, HandleIncarnation, LiveResources,
    NamespaceOperation, NativeBatch, NativeEntry, ObservationEvidence, ObservationInterval,
    OmissionCounts, OperationAuthority, OperationSlice, PageConsistency, PreparedOperation,
    ProjectionSettlement, RequestIntent, RequestOutcome, ResourceSettlement, RetainedOwnership,
    SettlementFacts, StopReason, Tick, WorkCost,
};
use crate::workspace_browser::wire::{BrowserErrorCode, BrowserLimitReason};

type Resolution = io::Result<Vec<SocketAddr>>;

/// Diagnostic facts of one operation: codes, counts and TLS facts only.
/// Native-only; never serialized, and never carrying server text or secrets.
#[derive(Clone, Debug, Default)]
pub(crate) struct FtpOperationFacts {
    pub establish: EstablishRecord,
    pub control: ControlFacts,
    pub transfer: TransferFacts,
    pub counters: ParseCounters,
    pub legal_end: Option<LegalEnd>,
    pub failure: Option<FtpError>,
    pub stopped: Option<StopReason>,
    pub batches: u64,
    pub entries: u64,
    pub max_batch_retained: usize,
    pub first_batch_at: Option<Tick>,
    pub cleanup: CleanupFacts,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CleanupFacts {
    pub finish_reason: Option<FinishReason>,
    pub control_phase: Option<ControlPhase>,
    pub abort: AbortFacts,
    pub quit_reply: Option<u16>,
    /// Closed without QUIT because the reply stream was not in step or the
    /// cleanup allowance was spent.
    pub retired_without_quit: bool,
    pub refused_actions: Vec<CleanupAction>,
    /// A host-name resolution was still running at settlement.
    pub resolver_quarantined: bool,
    pub settled: bool,
}

/// Retained bytes of one published batch. A byte count for the core's
/// account wrapper; the entries themselves move with the batch.
struct BatchRetention {
    bytes: u64,
    monitor: BatchMonitor,
}

#[derive(Clone, Default)]
struct BatchMonitor(Arc<std::sync::atomic::AtomicU64>);
impl RetainedOwnership for BatchMonitor {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: self.0.load(std::sync::atomic::Ordering::Acquire),
            ..LiveResources::default()
        }
    }
}
impl BatchRetention {
    fn new(bytes: u64, monitor: BatchMonitor) -> Self {
        monitor
            .0
            .fetch_add(bytes, std::sync::atomic::Ordering::AcqRel);
        Self { bytes, monitor }
    }
}
impl Drop for BatchRetention {
    fn drop(&mut self) {
        self.monitor
            .0
            .fetch_sub(self.bytes, std::sync::atomic::Ordering::AcqRel);
    }
}
impl RetainedOwnership for BatchRetention {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: self.bytes,
            ..LiveResources::default()
        }
    }
}

fn add_live(total: LiveResources, more: LiveResources) -> LiveResources {
    LiveResources {
        bytes: total.bytes.saturating_add(more.bytes),
        file_descriptors: total.file_descriptors.saturating_add(more.file_descriptors),
        sockets: total.sockets.saturating_add(more.sockets),
        tasks: total.tasks.saturating_add(more.tasks),
        permits: total.permits.saturating_add(more.permits),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Who pays for the connection permit while a host-name resolution runs.
enum PermitHolder {
    /// The operation still owns its permit.
    Operation,
    /// The operation settled while the resolver ran; the resolver releases
    /// this permit as it exits.
    Resolver(Box<dyn RetainedOwnership>),
    /// The resolver's closure has ended; nothing is left for it to release.
    Exited,
}

/// Ends the resolver's closure: releases a permit handed to it, whether the
/// closure returns, unwinds or is dropped without running.
struct ReleaseOnExit(Arc<Mutex<PermitHolder>>);

impl Drop for ReleaseOnExit {
    fn drop(&mut self) {
        // The lock is released before the permit drops.
        let held = std::mem::replace(&mut *lock(&self.0), PermitHolder::Exited);
        drop(held);
    }
}

/// A host-name resolution on a blocking task this operation owns. The system
/// resolver cannot be cancelled, so the task is joined, or it takes over the
/// connection permit at settlement and releases it itself as it exits.
pub(super) struct Resolver {
    pub(super) task: JoinHandle<Resolution>,
    holder: Arc<Mutex<PermitHolder>>,
}

impl Resolver {
    pub(super) fn spawn(resolve: ResolveFn, host: String, port: u16) -> Self {
        let holder = Arc::new(Mutex::new(PermitHolder::Operation));
        let release = ReleaseOnExit(Arc::clone(&holder));
        let task = tokio::task::spawn_blocking(move || {
            let resolution = resolve(&host, port);
            drop(release);
            resolution
        });
        Self { task, holder }
    }

    /// Hands the connection permit to the resolver still running. Returns it
    /// when the resolver's closure has already ended, for release now.
    fn hand_over(
        &self,
        reservations: Box<dyn RetainedOwnership>,
    ) -> Option<Box<dyn RetainedOwnership>> {
        let mut holder = lock(&self.holder);
        if matches!(*holder, PermitHolder::Operation) {
            *holder = PermitHolder::Resolver(reservations);
            None
        } else {
            Some(reservations)
        }
    }
}

/// A resolution that outlived its operation's settlement. Its live resources
/// reach zero on their own: the resolver releases the permit it took over as
/// its closure ends, then its task finishes. Dropping this owner early
/// releases nothing sooner; the running resolver keeps paying the permit.
pub(super) struct ResolverQuarantine(pub(super) Resolver);

impl RetainedOwnership for ResolverQuarantine {
    fn live_resources(&self) -> LiveResources {
        let held = match &*lock(&self.0.holder) {
            PermitHolder::Resolver(owner) => owner.live_resources(),
            PermitHolder::Operation | PermitHolder::Exited => LiveResources::default(),
        };
        let task = LiveResources {
            tasks: u32::from(!self.0.task.is_finished()),
            ..LiveResources::default()
        };
        add_live(held, task)
    }
}

#[derive(Clone)]
enum TerminalStep {
    End(Box<EnumerationEndEvidence>),
    Failed(BrowserFailure),
    Stopped,
}

impl TerminalStep {
    fn driver_step(&self) -> DriverStep {
        match self {
            Self::End(evidence) => DriverStep::End((**evidence).clone()),
            Self::Failed(failure) => DriverStep::Failed(failure.clone()),
            Self::Stopped => DriverStep::Stopped,
        }
    }
}

struct Terminal {
    step: TerminalStep,
    control: Option<ControlSession>,
    phase: ControlPhase,
}

struct OpenWindow {
    ticket: DispatchTicket,
    cost: WorkCost,
}

struct Streaming {
    control: ControlSession,
    transfer: ListingTransfer,
    window: Option<OpenWindow>,
}

enum Phase {
    Ready,
    Streaming(Box<Streaming>),
    Terminal(Box<Terminal>),
    Settling,
}

enum StreamStep {
    Batch(Box<NativeBatch>, Phase),
    Continue(Box<Streaming>),
    Terminal(Box<Terminal>),
}

/// Field order is drop order: if an operation is ever dropped without
/// `finish`, its connections and resolver task go before the credential and
/// the connection permit.
pub(crate) struct FtpOperation {
    phase: Phase,
    resolver: Option<Resolver>,
    grant: Option<FtpGrant>,
    reservations: Option<Box<dyn RetainedOwnership>>,
    shared: Arc<Shared>,
    slice: OperationSlice,
    preparation_cost: WorkCost,
    stop: FtpStop,
    authority: Arc<dyn OperationAuthority>,
    incarnation: HandleIncarnation,
    cost: WorkCost,
    cleanup_cost: WorkCost,
    control_bytes: u64,
    data_bytes_reported: u64,
    batches: u64,
    /// The previous demand's backpressure budget and when its batch returned.
    backpressure: Option<(u64, Tick)>,
    traversal_start: Option<Tick>,
    reported_omissions: OmissionCounts,
    retained_batches: BatchMonitor,
    end: Option<EnumerationEndEvidence>,
    facts: Arc<Mutex<FtpOperationFacts>>,
}

fn add_cost(total: &mut WorkCost, more: WorkCost) {
    total.authentications = total.authentications.saturating_add(more.authentications);
    total.logical_requests = total.logical_requests.saturating_add(more.logical_requests);
    total.physical_attempts = total
        .physical_attempts
        .saturating_add(more.physical_attempts);
    total.retries = total.retries.saturating_add(more.retries);
    total.read_ahead = total.read_ahead.saturating_add(more.read_ahead);
    total.source_bytes = total.source_bytes.saturating_add(more.source_bytes);
    total.late_bytes = total.late_bytes.saturating_add(more.late_bytes);
    total.decoded_bytes = total.decoded_bytes.saturating_add(more.decoded_bytes);
    total.entries = total.entries.saturating_add(more.entries);
    total.cleanup_calls = total.cleanup_calls.saturating_add(more.cleanup_calls);
    total.cleanup_bytes = total.cleanup_bytes.saturating_add(more.cleanup_bytes);
}

fn omissions(counters: &ParseCounters, known_truncated: bool) -> OmissionCounts {
    OmissionCounts {
        unrepresentable: counters.unrepresentable(),
        client_skipped: counters.client_skipped(),
        // FTP never discloses what a server skipped.
        server_skipped: None,
        known_truncated,
    }
}

/// The control-phase consequence of a failed control wait.
fn after_control_error(error: &FtpError, on_stop: ControlPhase) -> ControlPhase {
    if error.is_stop() {
        on_stop
    } else if matches!(error.detail, FtpDetail::Reply { .. }) {
        ControlPhase::Idle
    } else {
        ControlPhase::Unknown
    }
}

/// Qualification findings an establishment or listing failure reveals.
fn finding_of(error: &FtpError) -> Option<FtpQualificationFinding> {
    match error.detail {
        FtpDetail::Reply {
            step: FtpStep::AuthTls,
            code: 500..=599,
        } => Some(FtpQualificationFinding::TlsRefused),
        FtpDetail::Reply {
            step: FtpStep::Pbsz | FtpStep::Prot,
            code: 500..=599,
        } => Some(FtpQualificationFinding::DataProtectionRefused),
        FtpDetail::Reply {
            step: FtpStep::Preliminary,
            code: 500 | 502 | 504,
        }
        | FtpDetail::MachineListingNotAdvertised => {
            Some(FtpQualificationFinding::MachineListingUnavailable)
        }
        FtpDetail::DataCertificateMismatch => {
            Some(FtpQualificationFinding::DataCertificateMismatch)
        }
        _ => None,
    }
}

fn invalid_demand() -> FtpError {
    FtpError {
        detail: FtpDetail::InvalidDemand,
        ..FtpError::limit(BrowserLimitReason::ResidentCapacity)
    }
}

impl FtpOperation {
    pub(super) fn new(
        shared: Arc<Shared>,
        prepared: PreparedOperation<FtpGrant>,
        stop: FtpStop,
        authority: Arc<dyn OperationAuthority>,
        incarnation: HandleIncarnation,
    ) -> Self {
        Self {
            phase: Phase::Ready,
            resolver: None,
            grant: Some(prepared.grant),
            reservations: Some(prepared.reservations),
            shared,
            slice: prepared.slice,
            preparation_cost: prepared.preparation_cost,
            stop,
            authority,
            incarnation,
            cost: WorkCost::default(),
            cleanup_cost: WorkCost::default(),
            control_bytes: 0,
            data_bytes_reported: 0,
            batches: 0,
            backpressure: None,
            traversal_start: None,
            reported_omissions: OmissionCounts::default(),
            retained_batches: BatchMonitor::default(),
            end: None,
            facts: Arc::new(Mutex::new(FtpOperationFacts::default())),
        }
    }

    /// Shared diagnostics for the harness and tests; complete after finish.
    pub(crate) fn diagnostics(&self) -> Arc<Mutex<FtpOperationFacts>> {
        Arc::clone(&self.facts)
    }

    fn record(&self, update: impl FnOnce(&mut FtpOperationFacts)) {
        let mut facts = self
            .facts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        update(&mut facts);
    }

    fn now(&self) -> Tick {
        self.shared.clock.now()
    }

    /// Stop and the Slice wall, checked before any new dispatch or
    /// publication; already received lines never outrun either.
    fn gate(&self, step: FtpStep) -> Result<(), FtpError> {
        Guard::operation(&self.stop, &*self.shared.clock, self.slice.deadline).check(step)
    }

    /// The Slice's source bytes still unspent by control and data reads.
    fn source_left(&self) -> u64 {
        self.slice
            .limits
            .source_bytes
            .saturating_sub(self.control_bytes.saturating_add(self.data_bytes_reported))
    }

    fn admit(
        &self,
        action: AccessAction,
        reserved_input_bytes: u64,
    ) -> Result<DispatchTicket, FtpError> {
        let deadline = self.slice.completion_rule.attempt_deadline(
            self.slice.deadline,
            self.slice.deadline,
            self.slice
                .generation
                .and_then(|generation| generation.expires),
        );
        let intent = RequestIntent {
            action,
            scope: self.slice.scope.clone(),
            attempt: 1,
            requested_deadline: if action == AccessAction::Authenticate {
                crate::workspace_browser::policy::after(self.now(), self.slice.limits.connect)
                    .min(deadline)
            } else {
                deadline
            },
            reserved_input_bytes,
        };
        self.authority
            .admit_request(&self.slice, intent)
            .map_err(|failure| FtpError::from_authority(failure, AuthorityRefusal::Admission))
    }

    /// Consumes a ticket with the dispatch's actual cost; a failure or
    /// refusal still debits the work.
    fn complete(
        &mut self,
        ticket: DispatchTicket,
        result: Result<(), BrowserFailure>,
        cost: WorkCost,
    ) -> Result<ObservationEvidence, FtpError> {
        add_cost(&mut self.cost, cost);
        let outcome = RequestOutcome {
            completed_at: self.now(),
            result,
            cost,
        };
        match self.authority.complete_request(ticket, outcome) {
            CompletionDecision::Observed(observed) => Ok(observed.evidence),
            CompletionDecision::Refused(refused) => Err(FtpError::from_authority(
                refused.failure,
                AuthorityRefusal::Completion,
            )),
            // No valid registry record backs this operation any more: stop
            // without publishing, as for a cancellation.
            CompletionDecision::InvalidTicket(refusal) => Err(FtpError {
                code: BrowserErrorCode::Cancelled,
                axis: Some(BrowserLimitReason::Authorization),
                detail: FtpDetail::Authority(AuthorityRefusal::InvalidTicket(refusal)),
            }),
        }
    }

    fn terminal(
        &mut self,
        error: FtpError,
        control: Option<ControlSession>,
        phase: ControlPhase,
    ) -> Box<Terminal> {
        let step = if let FtpDetail::Stopped(reason) = error.detail {
            self.record(|facts| facts.stopped = Some(reason));
            TerminalStep::Stopped
        } else {
            self.record(|facts| facts.failure = Some(error));
            self.shared.record_failure(error);
            {
                let mut failure = error.browser_failure();
                failure.omissions = omissions(
                    &self
                        .facts
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .counters,
                    false,
                );
                TerminalStep::Failed(failure)
            }
        };
        Box::new(Terminal {
            step,
            control,
            phase,
        })
    }

    /// Closes a streaming transfer that will publish nothing more; its
    /// unparsed read-ahead is charged once, to `cost` or the operation.
    fn abandon(&mut self, streaming: &mut Streaming, cost: Option<&mut WorkCost>) {
        let discarded = streaming.transfer.close_data();
        match cost {
            Some(cost) => cost.read_ahead = cost.read_ahead.saturating_add(discarded),
            None => add_cost(
                &mut self.cost,
                WorkCost {
                    read_ahead: discarded,
                    ..WorkCost::default()
                },
            ),
        }
    }

    /// The configured host's addresses. An IP literal needs no resolver; a
    /// host name resolves on a blocking task this operation owns until it
    /// is joined or quarantined, so a stop never leaves it unaccounted.
    async fn resolve(&mut self, guard: &Guard<'_>) -> Result<Vec<SocketAddr>, FtpError> {
        let endpoint = &self.shared.endpoint;
        if let Ok(ip) = endpoint.host.parse::<IpAddr>() {
            return Ok(vec![SocketAddr::new(ip, endpoint.port)]);
        }
        let resolver = Resolver::spawn(self.shared.resolve, endpoint.host.clone(), endpoint.port);
        let timeout = self.shared.limits.connect_timeout;
        let task = &mut self.resolver.insert(resolver).task;
        // On a stop, timeout or the wall the unfinished task stays owned.
        let joined = guard.run(FtpStep::Resolve, timeout, task).await?;
        self.resolver = None;
        match joined {
            Ok(Ok(addresses)) if !addresses.is_empty() => Ok(addresses),
            Ok(Ok(_)) => Err(FtpError::io(
                FtpStep::Resolve,
                &io::Error::from(io::ErrorKind::NotFound),
            )),
            Ok(Err(error)) => Err(FtpError::io(FtpStep::Resolve, &error)),
            Err(_) => Err(FtpError::io(
                FtpStep::Resolve,
                &io::Error::from(io::ErrorKind::Interrupted),
            )),
        }
    }

    /// Ready → Streaming: authentication dispatch, FEAT, then the MLSD
    /// dispatch that opens the first window.
    async fn start(&mut self) -> Result<Box<Streaming>, Box<Terminal>> {
        let Some(grant) = self.grant.take() else {
            let error = FtpError::protocol(FtpDetail::InvalidDemand);
            return Err(self.terminal(error, None, ControlPhase::Idle));
        };
        let limits = self.shared.limits.clone();
        if let Err(error) = self.gate(FtpStep::Connect) {
            return Err(self.terminal(error, None, ControlPhase::Idle));
        }
        let auth = match self.admit(
            AccessAction::Authenticate,
            self.slice.limits.handshake_input_bytes,
        ) {
            Ok(ticket) => ticket,
            Err(error) => return Err(self.terminal(error, None, ControlPhase::Idle)),
        };
        let shared = Arc::clone(&self.shared);
        let stop = self.stop.clone();
        let guard = Guard::connection(
            &stop,
            &*shared.clock,
            self.slice.deadline,
            self.slice.limits.connect,
        );
        let addresses = match self.resolve(&guard).await {
            Ok(addresses) => addresses,
            Err(error) => {
                let cost = WorkCost {
                    logical_requests: 1,
                    ..WorkCost::default()
                };
                let _ = self.complete(auth, Err(error.browser_failure()), cost);
                return Err(self.terminal(error, None, ControlPhase::Idle));
            }
        };
        let config =
            tls::operation_config(&shared.base_tls, shared.tls_profile, shared.leaf.as_ref());
        let mut record = EstablishRecord::default();
        let established = ControlSession::establish(
            &shared.endpoint,
            &addresses,
            config,
            grant.credentials,
            &limits,
            self.source_left()
                .min(self.slice.limits.handshake_input_bytes),
            &guard,
            &mut record,
        )
        .await;
        let mut auth_cost = WorkCost {
            authentications: u64::from(record.user_sent),
            logical_requests: 1,
            physical_attempts: u64::from(record.connected),
            source_bytes: record.source_bytes,
            ..WorkCost::default()
        };
        self.control_bytes += record.source_bytes;
        self.record(|facts| facts.establish = record);
        let mut control = match established {
            Ok(control) => control,
            Err(error) => {
                if let Some(finding) = finding_of(&error) {
                    shared.observe(Some(finding));
                }
                let _ = self.complete(auth, Err(error.browser_failure()), auth_cost);
                return Err(self.terminal(error, None, ControlPhase::Idle));
            }
        };
        control.set_read_budget(self.source_left());
        let feat = control.feat(&guard).await;
        let feat_bytes = control.take_source_bytes();
        auth_cost.source_bytes += feat_bytes;
        self.control_bytes += feat_bytes;
        let control_facts = control.facts;
        self.record(|facts| facts.control = control_facts);
        let refusal = match feat {
            Err(error) => Some((
                error,
                after_control_error(&error, ControlPhase::AwaitingReply),
            )),
            Ok(feat) if feat.implemented && !feat.mlst => Some((
                FtpError::new(
                    BrowserErrorCode::UnsupportedPath,
                    FtpDetail::MachineListingNotAdvertised,
                ),
                ControlPhase::Idle,
            )),
            Ok(_) => None,
        };
        if let Some((error, phase)) = refusal {
            if let Some(finding) = finding_of(&error) {
                shared.observe(Some(finding));
            }
            let _ = self.complete(auth, Err(error.browser_failure()), auth_cost);
            return Err(self.terminal(error, Some(control), phase));
        }
        // The Mounted Root Check's Driver types the Mount path with MLST
        // before listing it, within the same control setup (WP11b review).
        let advertised_mlst = feat.is_ok_and(|feat| feat.mlst);
        if shared.mlst_root_probe {
            let probe = if advertised_mlst {
                control.set_read_budget(self.source_left());
                let reply = control.mlst(&self.slice.directory.locator, &guard).await;
                let mlst_bytes = control.take_source_bytes();
                auth_cost.source_bytes += mlst_bytes;
                auth_cost.logical_requests += 1;
                self.control_bytes += mlst_bytes;
                match reply {
                    Ok(reply) if reply.code == 250 => {
                        match super::mlsd::mlst_kind(&reply.text, &limits) {
                            Some(None) => Ok(RootProbe::Directory),
                            Some(Some(kind)) => Ok(RootProbe::NotDirectory(kind)),
                            None => Ok(RootProbe::Unavailable),
                        }
                    }
                    // Not implemented although advertised, or refused as a
                    // syntax error: no answer, so the listing decides.
                    Ok(reply) if matches!(reply.code, 500 | 501 | 502 | 504) => {
                        Ok(RootProbe::Unavailable)
                    }
                    // 550 (missing, refused or anything else) and every other
                    // reply: the server's answer about this path.
                    Ok(reply) => Err((
                        FtpError::reply(FtpStep::Mlst, reply.code),
                        ControlPhase::Idle,
                    )),
                    Err(error) => {
                        let phase = after_control_error(&error, ControlPhase::AwaitingReply);
                        Err((error, phase))
                    }
                }
            } else {
                Ok(RootProbe::Unavailable)
            };
            let refusal = match probe {
                Ok(probe) => {
                    shared.record_probe(probe);
                    match probe {
                        RootProbe::NotDirectory(_) => Some((
                            FtpError::new(
                                BrowserErrorCode::UnsupportedPath,
                                FtpDetail::NotDirectory,
                            ),
                            ControlPhase::Idle,
                        )),
                        RootProbe::Directory | RootProbe::Unavailable => None,
                    }
                }
                Err(refused) => Some(refused),
            };
            if let Some((error, phase)) = refusal {
                let _ = self.complete(auth, Err(error.browser_failure()), auth_cost);
                return Err(self.terminal(error, Some(control), phase));
            }
        }
        if let Err(error) = self.complete(auth, Ok(()), auth_cost) {
            return Err(self.terminal(error, Some(control), ControlPhase::Idle));
        }
        // The MLSD dispatch, which also opens the first window.
        if let Err(error) = self.gate(FtpStep::Epsv) {
            return Err(self.terminal(error, Some(control), ControlPhase::Idle));
        }
        let ticket = match self.admit(AccessAction::Enumerate, self.source_left()) {
            Ok(ticket) => ticket,
            Err(error) => return Err(self.terminal(error, Some(control), ControlPhase::Idle)),
        };
        let mut transfer_facts = TransferFacts::default();
        let command = ListingCommand {
            verb: b"MLSD",
            path: &self.slice.directory.locator,
            passive: shared.passive,
            incarnation: self.incarnation,
        };
        control.set_read_budget(self.source_left());
        let mut data_network = None;
        let opened = open_listing(
            &mut control,
            command,
            &limits,
            &guard,
            &mut transfer_facts,
            &mut data_network,
        )
        .await;
        let open_bytes = control.take_source_bytes();
        self.control_bytes += open_bytes;
        self.record(|facts| facts.transfer = transfer_facts);
        // The meter outlives a failed TLS future. A successful transfer keeps
        // its own copy and reports these same bytes with its first window.
        let failed_data_bytes = if opened.is_err() {
            data_network
                .as_ref()
                .map_or(0, |network| network.received())
        } else {
            0
        };
        self.data_bytes_reported += failed_data_bytes;
        let window_cost = WorkCost {
            logical_requests: 1,
            physical_attempts: u64::from(transfer_facts.passive.data_address.is_some()),
            source_bytes: open_bytes + failed_data_bytes,
            ..WorkCost::default()
        };
        match opened {
            Ok(transfer) => Ok(Box::new(Streaming {
                control,
                transfer,
                window: Some(OpenWindow {
                    ticket,
                    cost: window_cost,
                }),
            })),
            Err((error, phase)) => {
                if let Some(finding) = finding_of(&error) {
                    shared.observe(Some(finding));
                }
                let _ = self.complete(ticket, Err(error.browser_failure()), window_cost);
                Err(self.terminal(error, Some(control), phase))
            }
        }
    }

    fn window_caps(&self, demand: &BatchDemand) -> WindowCaps {
        let limits = &self.shared.limits;
        let retained = self
            .slice
            .limits
            .retained_bytes
            .saturating_sub(limits.fixed_buffer_bytes());
        WindowCaps {
            entries: demand.entries.min(limits.batch_entries),
            retained_bytes: demand
                .retained_bytes
                .min(usize::try_from(retained).unwrap_or(usize::MAX)),
            window_bytes: limits.window_bytes,
            total_entries: self.slice.limits.entries,
            total_data_bytes: self
                .slice
                .limits
                .source_bytes
                .saturating_sub(self.control_bytes),
        }
    }

    fn batch(
        &mut self,
        entries: Vec<NativeEntry>,
        retained: usize,
        evidence: ObservationEvidence,
        counters: &ParseCounters,
    ) -> NativeBatch {
        let cumulative = omissions(counters, false);
        let delta = OmissionCounts {
            unrepresentable: cumulative.unrepresentable - self.reported_omissions.unrepresentable,
            client_skipped: cumulative.client_skipped - self.reported_omissions.client_skipped,
            server_skipped: None,
            known_truncated: false,
        };
        self.reported_omissions = cumulative;
        self.batches += 1;
        let count = entries.len() as u64;
        let now = self.now();
        let batches = self.batches;
        self.record(|facts| {
            facts.batches = batches;
            facts.entries += count;
            facts.max_batch_retained = facts.max_batch_retained.max(retained);
            facts.first_batch_at.get_or_insert(now);
        });
        NativeBatch {
            entries,
            scope: self.slice.scope.clone(),
            evidence,
            // What the server sent; a batch never claims more.
            basis: CompletenessBasis::ServerReported,
            omissions: delta,
            directory: DirectoryObservation::NotObservable,
            ownership: Box::new(BatchRetention::new(
                retained as u64,
                self.retained_batches.clone(),
            )),
        }
    }

    fn end_evidence(
        &self,
        legal: &LegalEnd,
        last: &ObservationEvidence,
        counters: &ParseCounters,
    ) -> EnumerationEndEvidence {
        EnumerationEndEvidence {
            pass: self.slice.pass,
            directory_epoch: self.slice.directory.directory_epoch,
            capability_epoch: self.slice.capability_epoch,
            scope: self.slice.scope.clone(),
            interval: ObservationInterval {
                start: self.traversal_start.unwrap_or(last.interval.start),
                end: last.interval.end,
            },
            signal: CompletionSignal::AuthenticatedTlsCloseAndControlCompletion,
            legal_protocol_end: true,
            all_dispatched_results_processed: true,
            binding_and_query_still_applicable: true,
            consistency: PageConsistency::TraversalObservation,
            basis: if legal.truncated {
                CompletenessBasis::KnownTruncated
            } else {
                CompletenessBasis::ServerReported
            },
            omissions: omissions(counters, legal.truncated),
        }
    }

    /// One window of a streaming listing.
    async fn stream(&mut self, mut streaming: Box<Streaming>, demand: BatchDemand) -> StreamStep {
        if self.batches >= self.slice.limits.batches {
            let error = FtpError::limit(BrowserLimitReason::Requests);
            if let Some(OpenWindow { ticket, mut cost }) = streaming.window.take() {
                let bytes = streaming.transfer.data_bytes() - self.data_bytes_reported;
                self.data_bytes_reported += bytes;
                cost.source_bytes += bytes;
                self.abandon(&mut streaming, Some(&mut cost));
                let _ = self.complete(ticket, Err(error.browser_failure()), cost);
            }
            return StreamStep::Terminal(self.terminal(
                error,
                Some(streaming.control),
                ControlPhase::TransferOpen,
            ));
        }
        let shared = Arc::clone(&self.shared);
        let stop = self.stop.clone();
        let guard = Guard::operation(&stop, &*shared.clock, self.slice.deadline);
        if streaming.window.is_none() {
            return StreamStep::Terminal(self.terminal(
                FtpError::protocol(FtpDetail::InvalidDemand),
                Some(streaming.control),
                ControlPhase::TransferOpen,
            ));
        }
        let caps = self.window_caps(&demand);
        let read = streaming
            .transfer
            .read_window(caps, &shared.limits, &guard)
            .await;
        let Some(OpenWindow { ticket, mut cost }) = streaming.window.take() else {
            let error = FtpError::protocol(FtpDetail::InvalidDemand);
            return StreamStep::Terminal(self.terminal(
                error,
                Some(streaming.control),
                ControlPhase::Unknown,
            ));
        };
        let data_bytes = streaming.transfer.data_bytes() - self.data_bytes_reported;
        self.data_bytes_reported += data_bytes;
        cost.source_bytes += data_bytes;
        let counters = streaming.transfer.counters;
        let transfer_facts = streaming.transfer.facts;
        self.record(|facts| {
            facts.counters = counters;
            facts.transfer = transfer_facts;
        });
        let window = match read {
            Ok(window) => window,
            Err(error) => {
                // Stop, Slice wall or capacity: close data first; ABOR in finish.
                self.abandon(&mut streaming, Some(&mut cost));
                let _ = self.complete(ticket, Err(error.browser_failure()), cost);
                return StreamStep::Terminal(self.terminal(
                    error,
                    Some(streaming.control),
                    ControlPhase::TransferOpen,
                ));
            }
        };
        cost.entries += window.entries.len() as u64;
        cost.decoded_bytes += window.retained as u64;
        match window.end {
            WindowEnd::BatchFull | WindowEnd::WindowBytes => {
                // Nothing is published after a stop or the wall, even though
                // these entries were already decoded.
                if let Err(error) = self.gate(FtpStep::Data) {
                    self.abandon(&mut streaming, Some(&mut cost));
                    let _ = self.complete(ticket, Err(error.browser_failure()), cost);
                    return StreamStep::Terminal(self.terminal(
                        error,
                        Some(streaming.control),
                        ControlPhase::TransferOpen,
                    ));
                }
                match self.authority.admit_delivery(&ticket) {
                    Ok(()) => {
                        let evidence = ObservationEvidence {
                            interval: ObservationInterval {
                                start: ticket.dispatched_at,
                                end: self.now(),
                            },
                            native_sequence:
                                crate::workspace_browser::contract::NativeObservationSequence(
                                    ticket.id.0,
                                ),
                            entry_generation: None,
                            directory_epoch: ticket.directory_epoch,
                            capability_epoch: ticket.capability_epoch,
                        };
                        self.traversal_start.get_or_insert(evidence.interval.start);
                        streaming.window = Some(OpenWindow { ticket, cost });
                        if window.entries.is_empty() {
                            return StreamStep::Continue(streaming);
                        }
                        let batch =
                            self.batch(window.entries, window.retained, evidence, &counters);
                        StreamStep::Batch(Box::new(batch), Phase::Streaming(streaming))
                    }
                    Err(refused) => {
                        let error =
                            FtpError::from_authority(refused.failure, AuthorityRefusal::Completion);
                        self.abandon(&mut streaming, Some(&mut cost));
                        let _ = self.complete(ticket, Err(error.browser_failure()), cost);
                        StreamStep::Terminal(self.terminal(
                            error,
                            Some(streaming.control),
                            ControlPhase::TransferOpen,
                        ))
                    }
                }
            }
            WindowEnd::Limit(axis) => {
                // Past the Slice's entry or byte limit: close data now, ABOR
                // in finish. The entries read within the limit are still
                // published, unless a stop or the wall came first; the
                // operation then fails with that limit.
                self.abandon(&mut streaming, Some(&mut cost));
                let limit = FtpError::limit(axis);
                let refusal = match self.gate(FtpStep::Data) {
                    Err(error) => Some(error),
                    Ok(()) if window.entries.is_empty() => Some(limit),
                    Ok(()) => None,
                };
                if let Some(error) = refusal {
                    let _ = self.complete(ticket, Err(error.browser_failure()), cost);
                    return StreamStep::Terminal(self.terminal(
                        error,
                        Some(streaming.control),
                        ControlPhase::TransferOpen,
                    ));
                }
                let evidence = match self.complete(ticket, Ok(()), cost) {
                    Ok(evidence) => evidence,
                    Err(refused) => {
                        return StreamStep::Terminal(self.terminal(
                            refused,
                            Some(streaming.control),
                            ControlPhase::TransferOpen,
                        ));
                    }
                };
                self.traversal_start.get_or_insert(evidence.interval.start);
                let batch = self.batch(window.entries, window.retained, evidence, &counters);
                let terminal =
                    self.terminal(limit, Some(streaming.control), ControlPhase::TransferOpen);
                StreamStep::Batch(Box::new(batch), Phase::Terminal(terminal))
            }
            WindowEnd::Ended(data_end) => {
                streaming
                    .transfer
                    .close_after_end(&shared.limits, &guard)
                    .await;
                streaming.control.set_read_budget(self.source_left());
                let completion = streaming
                    .control
                    .read_reply(&guard, FtpStep::Completion)
                    .await;
                let reply_bytes = streaming.control.take_source_bytes();
                self.control_bytes += reply_bytes;
                cost.source_bytes += reply_bytes;
                let (outcome, phase) = match completion {
                    Ok(reply) => {
                        let code = reply.code;
                        self.record(|facts| facts.transfer.completion = Some(code));
                        (evidence::classify(data_end, &reply), ControlPhase::Idle)
                    }
                    Err(error) => {
                        let phase = after_control_error(&error, ControlPhase::AwaitingReply);
                        (Err(error), phase)
                    }
                };
                if let Ok(legal) = &outcome {
                    let legal = *legal;
                    self.record(|facts| facts.legal_end = Some(legal));
                }
                self.finish_window(
                    ticket,
                    cost,
                    window.entries,
                    window.retained,
                    &counters,
                    outcome,
                    streaming.control,
                    phase,
                )
            }
        }
    }

    /// Settles the window in which the transfer ended. Only a legal end,
    /// still before a stop or the wall, publishes its last entries and End.
    /// A window whose transfer failed (an unauthenticated end, a failure
    /// reply, a missing completion) publishes nothing: a conservative choice,
    /// as the failure leaves unknown how far its lines describe the listing.
    #[allow(clippy::too_many_arguments)]
    fn finish_window(
        &mut self,
        ticket: DispatchTicket,
        cost: WorkCost,
        entries: Vec<NativeEntry>,
        retained: usize,
        counters: &ParseCounters,
        outcome: Result<LegalEnd, FtpError>,
        control: ControlSession,
        phase: ControlPhase,
    ) -> StreamStep {
        let outcome = outcome.and_then(|legal| self.gate(FtpStep::Completion).map(|()| legal));
        let legal = match outcome {
            Ok(legal) => legal,
            Err(error) => {
                let _ = self.complete(ticket, Err(error.browser_failure()), cost);
                return StreamStep::Terminal(self.terminal(error, Some(control), phase));
            }
        };
        let evidence = match self.complete(ticket, Ok(()), cost) {
            Ok(evidence) => evidence,
            Err(refused) => {
                return StreamStep::Terminal(self.terminal(refused, Some(control), phase));
            }
        };
        self.traversal_start.get_or_insert(evidence.interval.start);
        let end = self.end_evidence(&legal, &evidence, counters);
        self.end = Some(end.clone());
        // A legal MLSD listing requalifies the endpoint.
        self.shared.observe(None);
        let terminal = Box::new(Terminal {
            step: TerminalStep::End(Box::new(end)),
            control: Some(control),
            phase,
        });
        if entries.is_empty() {
            return StreamStep::Terminal(terminal);
        }
        let batch = self.batch(entries, retained, evidence, counters);
        StreamStep::Batch(Box::new(batch), Phase::Terminal(terminal))
    }

    fn admit_cleanup(&mut self, action: CleanupAction) -> Option<CleanupTicket> {
        match self.authority.admit_cleanup(self.slice.id, action) {
            Ok(ticket) => Some(ticket),
            Err(_) => {
                self.record(|facts| facts.cleanup.refused_actions.push(action));
                None
            }
        }
    }

    /// What this ticket may spend: the lesser of the Slice's remaining
    /// cleanup allowance and the ticket's own.
    fn cleanup_budget(&self, ticket: &CleanupTicket) -> CleanupBudget {
        let allowance = &self.slice.cleanup;
        CleanupBudget {
            calls: allowance
                .calls
                .saturating_sub(self.cleanup_cost.cleanup_calls)
                .min(ticket.allowance.calls),
            bytes: allowance
                .bytes
                .saturating_sub(self.cleanup_cost.cleanup_bytes)
                .min(ticket.allowance.bytes),
        }
    }

    fn cleanup_deadline(&self, ticket: &CleanupTicket) -> Tick {
        self.slice
            .cleanup
            .deadline
            .min(ticket.allowance.deadline)
            .min(crate::workspace_browser::policy::after(
                self.now(),
                self.shared.limits.reply_timeout,
            ))
    }

    fn complete_cleanup(&mut self, ticket: CleanupTicket, calls: u64, bytes: u64) {
        let cost = WorkCost {
            cleanup_calls: calls,
            cleanup_bytes: bytes,
            ..WorkCost::default()
        };
        add_cost(&mut self.cleanup_cost, cost);
        let _ = self.authority.complete_cleanup(ticket, cost);
    }

    /// Returns whether the reply stream is known to be in step afterwards.
    async fn settle_control(&mut self, control: &mut ControlSession, phase: ControlPhase) -> bool {
        let mut abort = AbortFacts::default();
        let synced = match phase {
            ControlPhase::Idle => true,
            ControlPhase::Unknown => false,
            ControlPhase::TransferOpen => {
                match self.admit_cleanup(CleanupAction::AbortOwnedTransfer) {
                    None => false,
                    Some(ticket) => {
                        let shared = Arc::clone(&self.shared);
                        let guard = Guard::cleanup(&*shared.clock, self.cleanup_deadline(&ticket));
                        let mut budget = self.cleanup_budget(&ticket);
                        let calls = budget.calls;
                        let answered = send_abort(control, &guard, &mut abort, &mut budget).await;
                        let bytes = control.take_source_bytes();
                        self.complete_cleanup(ticket, calls - budget.calls, bytes);
                        answered && self.run_sentinel(control, &mut abort).await
                    }
                }
            }
            ControlPhase::AwaitingReply => self.run_sentinel(control, &mut abort).await,
        };
        self.record(|facts| facts.cleanup.abort = abort);
        synced
    }

    async fn run_sentinel(&mut self, control: &mut ControlSession, abort: &mut AbortFacts) -> bool {
        let Some(ticket) = self.admit_cleanup(CleanupAction::ConsumeFinalControlReply) else {
            return false;
        };
        let shared = Arc::clone(&self.shared);
        let guard = Guard::cleanup(&*shared.clock, self.cleanup_deadline(&ticket));
        let mut budget = self.cleanup_budget(&ticket);
        let calls = budget.calls;
        let synced = sentinel(control, &guard, abort, &mut budget).await;
        let bytes = control.take_source_bytes();
        self.complete_cleanup(ticket, calls - budget.calls, bytes);
        synced
    }

    /// Joins a resolver task a stop left running, within the cleanup
    /// allowance; returns it while it still runs.
    async fn join_resolver(&mut self) -> Option<Resolver> {
        let mut resolver = self.resolver.take()?;
        if resolver.task.is_finished() {
            return None;
        }
        let Some(ticket) = self.admit_cleanup(CleanupAction::JoinOwnedTask) else {
            return Some(resolver);
        };
        let joined = if ticket.allowance.tasks > 0 && self.slice.cleanup.tasks > 0 {
            let shared = Arc::clone(&self.shared);
            let guard = Guard::cleanup(&*shared.clock, self.cleanup_deadline(&ticket));
            guard
                .run(FtpStep::Resolve, Duration::MAX, &mut resolver.task)
                .await
                .is_ok()
        } else {
            false
        };
        self.complete_cleanup(ticket, 0, 0);
        // A joined task has exited; polling it again would be invalid.
        (!joined).then_some(resolver)
    }
}

impl NamespaceOperation for FtpOperation {
    type Continuation = FtpContinuation;
    type Stop = FtpStop;

    fn stop_handle(&self) -> Self::Stop {
        self.stop.clone()
    }

    async fn next(&mut self, demand: BatchDemand) -> DriverStep {
        let called_at = self.now();
        // A paused stream holds the server's data connection: the gap since
        // the previous batch returned may not exceed that demand's budget
        // (its backpressure deadline relative to when it was made).
        let stalled = self
            .backpressure
            .take()
            .is_some_and(|(budget, returned_at)| {
                called_at.0.saturating_sub(returned_at.0) > budget
            });
        let budget = u64::try_from(demand.backpressure_budget.as_millis()).unwrap_or(u64::MAX);
        // A demand that can hold no entry is refused before any sign-in.
        let invalid = demand.entries == 0 || demand.retained_bytes == 0;
        loop {
            match std::mem::replace(&mut self.phase, Phase::Settling) {
                Phase::Terminal(terminal) => {
                    let step = terminal.step.driver_step();
                    self.phase = Phase::Terminal(terminal);
                    return step;
                }
                Phase::Settling => {
                    return self
                        .terminal(
                            FtpError::protocol(FtpDetail::InvalidDemand),
                            None,
                            ControlPhase::Unknown,
                        )
                        .step
                        .driver_step();
                }
                Phase::Ready if invalid => {
                    self.phase =
                        Phase::Terminal(self.terminal(invalid_demand(), None, ControlPhase::Idle));
                }
                Phase::Ready => {
                    self.phase = match self.start().await {
                        Ok(streaming) => Phase::Streaming(streaming),
                        Err(terminal) => Phase::Terminal(terminal),
                    };
                }
                Phase::Streaming(mut streaming) if stalled || invalid => {
                    let error = if stalled {
                        FtpError::limit(BrowserLimitReason::Backpressure)
                    } else {
                        invalid_demand()
                    };
                    match streaming.window.take() {
                        Some(OpenWindow { ticket, mut cost }) => {
                            self.abandon(&mut streaming, Some(&mut cost));
                            let _ = self.complete(ticket, Err(error.browser_failure()), cost);
                        }
                        None => self.abandon(&mut streaming, None),
                    }
                    self.phase = Phase::Terminal(self.terminal(
                        error,
                        Some(streaming.control),
                        ControlPhase::TransferOpen,
                    ));
                }
                Phase::Streaming(streaming) => match self.stream(streaming, demand).await {
                    StreamStep::Batch(batch, phase) => {
                        self.phase = phase;
                        self.backpressure = Some((budget, self.now()));
                        return DriverStep::Batch(*batch);
                    }
                    StreamStep::Continue(streaming) => {
                        self.phase = Phase::Streaming(streaming);
                    }
                    StreamStep::Terminal(terminal) => {
                        self.phase = Phase::Terminal(terminal);
                    }
                },
            }
        }
    }

    async fn finish(mut self, reason: FinishReason) -> DriverSettlement<Self::Continuation> {
        self.record(|facts| facts.cleanup.finish_reason = Some(reason));
        let (control, phase) = match std::mem::replace(&mut self.phase, Phase::Settling) {
            Phase::Ready | Phase::Settling => (None, ControlPhase::Idle),
            Phase::Streaming(mut streaming) => {
                // The core stopped polling before a terminal step.
                match streaming.window.take() {
                    Some(OpenWindow { ticket, mut cost }) => {
                        self.abandon(&mut streaming, Some(&mut cost));
                        let failure = FtpError::stopped(StopReason::Cancelled).browser_failure();
                        let _ = self.complete(ticket, Err(failure), cost);
                    }
                    None => self.abandon(&mut streaming, None),
                }
                (Some(streaming.control), ControlPhase::TransferOpen)
            }
            Phase::Terminal(terminal) => (terminal.control, terminal.phase),
        };
        // The credential owner is a local value: dropping it is its release.
        drop(self.grant.take());
        self.record(|facts| facts.cleanup.control_phase = Some(phase));
        if let Some(mut control) = control {
            control.begin_cleanup();
            let synced = self.settle_control(&mut control, phase).await;
            // Never reused: even a synced connection only ends with QUIT.
            let quit = if synced {
                self.admit_cleanup(CleanupAction::CloseOwnedChannel)
            } else {
                None
            };
            match quit {
                Some(ticket) => {
                    let shared = Arc::clone(&self.shared);
                    let guard = Guard::cleanup(&*shared.clock, self.cleanup_deadline(&ticket));
                    let mut budget = self.cleanup_budget(&ticket);
                    let calls = budget.calls;
                    let (code, bytes) = control.quit(&guard, &mut budget).await;
                    self.complete_cleanup(ticket, calls - budget.calls, bytes);
                    self.record(|facts| {
                        facts.cleanup.quit_reply = code;
                        facts.cleanup.retired_without_quit = code.is_none();
                    });
                }
                None => {
                    drop(control);
                    self.record(|facts| facts.cleanup.retired_without_quit = true);
                }
            }
        }
        // Both sockets are closed. A resolver that has not exited takes over
        // the connection permit and releases it itself as it exits, so the
        // quarantine's live resources reach zero without anyone dropping
        // it; otherwise the permit returns now.
        let quarantine = self
            .join_resolver()
            .await
            .map(|resolver| {
                if let Some(reservations) = self.reservations.take() {
                    // Handed back only if the resolver ended meanwhile.
                    drop(resolver.hand_over(reservations));
                }
                let owner = ResolverQuarantine(resolver);
                let live = owner.live_resources();
                (owner, live)
            })
            // Already at zero: nothing is left to wait for.
            .filter(|(_, live)| *live != LiveResources::default());
        drop(self.reservations.take());
        let quarantined = quarantine.is_some();
        let remaining = crate::workspace_browser::contract::combine_owners(
            quarantine.map(|(owner, _)| Box::new(owner) as Box<dyn RetainedOwnership>),
            (self.retained_batches.live_resources().bytes > 0)
                .then(|| Box::new(self.retained_batches.clone()) as Box<dyn RetainedOwnership>),
        );
        let live = remaining
            .as_ref()
            .map_or(LiveResources::default(), |owner| owner.live_resources());
        let resources = if quarantined {
            ResourceSettlement::Quarantined
        } else if remaining.is_some() {
            ResourceSettlement::TransferredToObservation
        } else {
            ResourceSettlement::Released
        };
        let mut total = self.preparation_cost;
        add_cost(&mut total, self.cost);
        add_cost(&mut total, self.cleanup_cost);
        let facts = SettlementFacts {
            omissions: self.end.as_ref().map_or_else(
                || {
                    omissions(
                        &self
                            .facts
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .counters,
                        false,
                    )
                },
                |end| end.omissions,
            ),
            capability: Some(self.shared.finding()),
            enumeration: self.end.clone(),
            projection: ProjectionSettlement::Pending,
            resources,
            live,
            cost: total,
        };
        let settlement = crate::workspace_browser::contract::Settlement {
            operation: self.slice.id,
            facts,
            remaining,
        };
        self.record(|facts| {
            facts.cleanup.resolver_quarantined = quarantined;
            facts.cleanup.settled = true;
        });
        DriverSettlement {
            settlement,
            continuation: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    /// One connection permit that records its release.
    struct Permit(Arc<AtomicBool>);

    impl RetainedOwnership for Permit {
        fn live_resources(&self) -> LiveResources {
            LiveResources {
                permits: 1,
                ..LiveResources::default()
            }
        }
    }

    impl Drop for Permit {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    fn resolved(_: &str, port: u16) -> Resolution {
        Ok(vec![SocketAddr::from(([127, 0, 0, 1], port))])
    }

    fn unwinding(_: &str, _: u16) -> Resolution {
        std::thread::sleep(Duration::from_millis(500));
        panic!("the resolver failed");
    }

    #[tokio::test]
    async fn a_resolver_that_already_ended_hands_its_permit_back() {
        let mut resolver = Resolver::spawn(resolved, "ftps.test".into(), 990);
        let _ = (&mut resolver.task).await;
        let released = Arc::new(AtomicBool::new(false));
        // Nothing would release a permit left with a resolver that ended.
        let returned = resolver.hand_over(Box::new(Permit(Arc::clone(&released))));
        assert!(returned.is_some());
        drop(returned);
        assert!(released.load(Ordering::SeqCst));
        assert_eq!(
            ResolverQuarantine(resolver).live_resources(),
            LiveResources::default()
        );
    }

    #[tokio::test]
    async fn a_resolver_that_unwinds_still_releases_the_permit_it_took_over() {
        let resolver = Resolver::spawn(unwinding, "ftps.test".into(), 990);
        let released = Arc::new(AtomicBool::new(false));
        assert!(
            resolver
                .hand_over(Box::new(Permit(Arc::clone(&released))))
                .is_none()
        );
        let quarantine = ResolverQuarantine(resolver);
        assert_eq!(
            quarantine.live_resources(),
            LiveResources {
                tasks: 1,
                permits: 1,
                ..LiveResources::default()
            }
        );
        for _ in 0..300 {
            if quarantine.live_resources() == LiveResources::default() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(quarantine.live_resources(), LiveResources::default());
        assert!(released.load(Ordering::SeqCst));
    }
}
