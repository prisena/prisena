//! One finite FTPS listing operation over the frozen Driver contract.
//!
//! ```text
//! Ready ──next──► control: TCP, TLS, PBSZ/PROT, USER/PASS, FEAT   (Authenticate ticket)
//!       └───────► EPSV/PASV, data connect, MLSD, 150 ∥ data TLS     (first window ticket)
//! Streaming ─next─► bounded window ──► Batch                       (one ticket per window)
//!            └────► data end + completion reply ──► End | Failed
//! any wait ──stop──► close data ──► Stopped
//! finish: ABOR + NOOP sentinel | sentinel | QUIT | retire ──► permit released ──► settle
//! ```
//!
//! Each published window is admitted and completed as its own dispatch, so
//! cancellation, revocation and the deadline gate every batch before it is
//! published and before more of the stream is read. Only the opening window
//! reports the MLSD request and the data-connection attempt; continuation
//! windows report the bytes and entries they actually read. The control
//! connection is never reused: every operation opens, settles and closes
//! its own pair of connections.

use std::sync::{Arc, Mutex};

use super::control::{ControlFacts, ControlSession, EstablishRecord};
use super::evidence::{self, LegalEnd};
use super::failure::{AuthorityRefusal, FtpDetail, FtpError, FtpStep};
use super::mlsd::ParseCounters;
use super::stop::{FtpStop, Guard};
use super::transfer::{
    AbortFacts, ControlPhase, ListingCommand, ListingTransfer, TransferFacts, WindowCaps,
    WindowEnd, open_listing, send_abort, sentinel,
};
use super::{FtpContinuation, FtpGrant, FtpQualificationFinding, Shared, tls};
use crate::workspace_browser::contract::{
    AccessAction, BatchDemand, BrowserFailure, CleanupAction, CleanupTicket, CompletenessBasis,
    CompletionDecision, CompletionSignal, DirectoryObservation, DispatchTicket, DriverSettlement,
    DriverStep, EnumerationEndEvidence, FinishReason, HandleIncarnation, LiveResources,
    NamespaceOperation, NativeBatch, NativeEntry, ObservationEvidence, ObservationInterval,
    OmissionCounts, OperationAuthority, OperationSlice, PageConsistency, PreparedOperation,
    ProjectionSettlement, RequestIntent, RequestOutcome, ResourceSettlement, RetainedOwnership,
    Settlement, SettlementFacts, StopReason, Tick, WorkCost,
};
use crate::workspace_browser::wire::{BrowserErrorCode, BrowserLimitReason};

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
    /// The data connection was already closed when ABOR was sent.
    pub data_closed_before_abort: bool,
    pub abort: AbortFacts,
    pub quit_reply: Option<u16>,
    /// Closed without QUIT because the reply stream was not in step.
    pub retired_without_quit: bool,
    pub refused_actions: Vec<CleanupAction>,
    pub settled: bool,
}

/// Retained bytes of one published batch. A byte count for the core's
/// account wrapper; the entries themselves move with the batch.
struct BatchRetention {
    bytes: u64,
}

impl RetainedOwnership for BatchRetention {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: self.bytes,
            ..LiveResources::default()
        }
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

pub(crate) struct FtpOperation {
    shared: Arc<Shared>,
    slice: OperationSlice,
    grant: Option<FtpGrant>,
    reservations: Option<Box<dyn RetainedOwnership>>,
    preparation_cost: WorkCost,
    stop: FtpStop,
    authority: Arc<dyn OperationAuthority>,
    incarnation: HandleIncarnation,
    phase: Phase,
    cost: WorkCost,
    cleanup_cost: WorkCost,
    control_bytes: u64,
    data_bytes_reported: u64,
    batches: u64,
    /// The previous demand's backpressure budget and when its batch returned.
    backpressure: Option<(u64, Tick)>,
    traversal_start: Option<Tick>,
    reported_omissions: OmissionCounts,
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
        _ => None,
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
            shared,
            slice: prepared.slice,
            grant: Some(prepared.grant),
            reservations: Some(prepared.reservations),
            preparation_cost: prepared.preparation_cost,
            stop,
            authority,
            incarnation,
            phase: Phase::Ready,
            cost: WorkCost::default(),
            cleanup_cost: WorkCost::default(),
            control_bytes: 0,
            data_bytes_reported: 0,
            batches: 0,
            backpressure: None,
            traversal_start: None,
            reported_omissions: OmissionCounts::default(),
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
            attempt: 0,
            requested_deadline: deadline,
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
            TerminalStep::Failed(error.browser_failure())
        };
        Box::new(Terminal {
            step,
            control,
            phase,
        })
    }

    /// Ready → Streaming: authentication dispatch, FEAT, then the MLSD
    /// dispatch that opens the first window.
    async fn start(&mut self) -> Result<Box<Streaming>, Box<Terminal>> {
        let Some(grant) = self.grant.take() else {
            let error = FtpError::protocol(FtpDetail::InvalidDemand);
            return Err(self.terminal(error, None, ControlPhase::Idle));
        };
        let limits = self.shared.limits.clone();
        let auth = match self.admit(
            AccessAction::Authenticate,
            limits.reply_total_bytes as u64 * 8,
        ) {
            Ok(ticket) => ticket,
            Err(error) => return Err(self.terminal(error, None, ControlPhase::Idle)),
        };
        let shared = Arc::clone(&self.shared);
        let stop = self.stop.clone();
        let guard = Guard::operation(&stop, &*shared.clock, self.slice.deadline);
        let config = tls::operation_config(&shared.base_tls, shared.tls_profile);
        let mut record = EstablishRecord::default();
        let established = ControlSession::establish(
            &shared.endpoint,
            config,
            grant.credentials,
            &limits,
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
        if let Err(error) = self.complete(auth, Ok(()), auth_cost) {
            return Err(self.terminal(error, Some(control), ControlPhase::Idle));
        }
        // The MLSD dispatch, which also opens the first window.
        let ticket = match self.admit(AccessAction::Enumerate, limits.window_bytes) {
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
        let opened =
            open_listing(&mut control, command, &limits, &guard, &mut transfer_facts).await;
        let open_bytes = control.take_source_bytes();
        self.control_bytes += open_bytes;
        self.record(|facts| facts.transfer = transfer_facts);
        let window_cost = WorkCost {
            logical_requests: 1,
            physical_attempts: u64::from(transfer_facts.passive.data_address.is_some()),
            source_bytes: open_bytes,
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
            directory: DirectoryObservation::Unchanged,
            ownership: Box::new(BatchRetention {
                bytes: retained as u64,
            }),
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
        let shared = Arc::clone(&self.shared);
        let stop = self.stop.clone();
        let guard = Guard::operation(&stop, &*shared.clock, self.slice.deadline);
        if streaming.window.is_none() {
            if self.batches >= self.slice.limits.batches {
                streaming.transfer.close_data();
                let error = FtpError::limit(BrowserLimitReason::Requests);
                return StreamStep::Terminal(self.terminal(
                    error,
                    Some(streaming.control),
                    ControlPhase::TransferOpen,
                ));
            }
            match self.admit(AccessAction::Enumerate, shared.limits.window_bytes) {
                Ok(ticket) => {
                    streaming.window = Some(OpenWindow {
                        ticket,
                        cost: WorkCost::default(),
                    });
                }
                Err(error) => {
                    streaming.transfer.close_data();
                    return StreamStep::Terminal(self.terminal(
                        error,
                        Some(streaming.control),
                        ControlPhase::TransferOpen,
                    ));
                }
            }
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
                streaming.transfer.close_data();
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
        cost.read_ahead += streaming.transfer.read_ahead() as u64;
        match window.end {
            WindowEnd::BatchFull | WindowEnd::WindowBytes => {
                match self.complete(ticket, Ok(()), cost) {
                    Ok(evidence) => {
                        self.traversal_start.get_or_insert(evidence.interval.start);
                        if window.entries.is_empty() {
                            return StreamStep::Continue(streaming);
                        }
                        let batch =
                            self.batch(window.entries, window.retained, evidence, &counters);
                        StreamStep::Batch(Box::new(batch), Phase::Streaming(streaming))
                    }
                    Err(error) => {
                        streaming.transfer.close_data();
                        StreamStep::Terminal(self.terminal(
                            error,
                            Some(streaming.control),
                            ControlPhase::TransferOpen,
                        ))
                    }
                }
            }
            WindowEnd::Limit(axis) => {
                streaming.transfer.close_data();
                let error = FtpError::limit(axis);
                self.finish_window(
                    ticket,
                    cost,
                    window.entries,
                    window.retained,
                    &counters,
                    Err(error),
                    streaming.control,
                    ControlPhase::TransferOpen,
                )
            }
            WindowEnd::Ended(data_end) => {
                streaming
                    .transfer
                    .close_after_end(&shared.limits, &guard)
                    .await;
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

    /// Settles the window in which the transfer ended or hit a limit: its
    /// authentic entries are still published, then the terminal step.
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
        // Entries decoded from authenticated records stay observations even
        // when the end is not legal, but nothing is published after a stop.
        let stopped = matches!(&outcome, Err(error) if error.is_stop());
        let entries = if stopped { Vec::new() } else { entries };
        let result = match &outcome {
            Err(error) if entries.is_empty() => Err(error.browser_failure()),
            _ => Ok(()),
        };
        let evidence = match self.complete(ticket, result, cost) {
            Ok(evidence) => evidence,
            Err(refused) => {
                // A failed transfer keeps its own cause; a refused legal end
                // reports the authority's refusal.
                let error = match outcome {
                    Err(error) => error,
                    Ok(_) => refused,
                };
                return StreamStep::Terminal(self.terminal(error, Some(control), phase));
            }
        };
        self.traversal_start.get_or_insert(evidence.interval.start);
        let terminal = match outcome {
            Ok(legal) => {
                let end = self.end_evidence(&legal, &evidence, counters);
                self.end = Some(end.clone());
                // A legal MLSD listing requalifies the endpoint.
                self.shared.observe(None);
                Box::new(Terminal {
                    step: TerminalStep::End(Box::new(end)),
                    control: Some(control),
                    phase,
                })
            }
            Err(error) => self.terminal(error, Some(control), phase),
        };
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

    fn complete_cleanup(&mut self, ticket: CleanupTicket, bytes: u64) {
        let cost = WorkCost {
            cleanup_calls: 1,
            cleanup_bytes: bytes,
            ..WorkCost::default()
        };
        add_cost(&mut self.cleanup_cost, cost);
        let _ = self.authority.complete_cleanup(ticket, cost);
    }

    /// Returns whether the reply stream is known to be in step afterwards.
    async fn settle_control(
        &mut self,
        control: &mut ControlSession,
        phase: ControlPhase,
        guard: &Guard<'_>,
    ) -> bool {
        let mut abort = AbortFacts::default();
        let synced = match phase {
            ControlPhase::Idle => true,
            ControlPhase::Unknown => false,
            ControlPhase::TransferOpen => {
                self.record(|facts| facts.cleanup.data_closed_before_abort = true);
                match self.admit_cleanup(CleanupAction::AbortOwnedTransfer) {
                    None => false,
                    Some(ticket) => {
                        let answered = send_abort(control, guard, &mut abort).await;
                        let bytes = control.take_source_bytes();
                        self.complete_cleanup(ticket, bytes);
                        answered && self.run_sentinel(control, guard, &mut abort).await
                    }
                }
            }
            ControlPhase::AwaitingReply => self.run_sentinel(control, guard, &mut abort).await,
        };
        self.record(|facts| facts.cleanup.abort = abort);
        synced
    }

    async fn run_sentinel(
        &mut self,
        control: &mut ControlSession,
        guard: &Guard<'_>,
        abort: &mut AbortFacts,
    ) -> bool {
        let Some(ticket) = self.admit_cleanup(CleanupAction::ConsumeFinalControlReply) else {
            return false;
        };
        let synced = sentinel(control, guard, abort).await;
        let bytes = control.take_source_bytes();
        self.complete_cleanup(ticket, bytes);
        synced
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
        let budget = demand.backpressure_deadline.0.saturating_sub(called_at.0);
        loop {
            match std::mem::replace(&mut self.phase, Phase::Settling) {
                Phase::Terminal(terminal) => {
                    let step = terminal.step.driver_step();
                    self.phase = Phase::Terminal(terminal);
                    return step;
                }
                Phase::Settling => {
                    return DriverStep::Failed(
                        FtpError::protocol(FtpDetail::InvalidDemand).browser_failure(),
                    );
                }
                Phase::Ready => {
                    self.phase = match self.start().await {
                        Ok(streaming) => Phase::Streaming(streaming),
                        Err(terminal) => Phase::Terminal(terminal),
                    };
                }
                Phase::Streaming(mut streaming) => {
                    let invalid = demand.entries == 0 || demand.retained_bytes == 0;
                    if stalled || invalid {
                        streaming.transfer.close_data();
                        if let Some(window) = streaming.window.take() {
                            let reason = if stalled {
                                BrowserLimitReason::Backpressure
                            } else {
                                BrowserLimitReason::ResidentCapacity
                            };
                            let failure = FtpError::limit(reason).browser_failure();
                            let _ = self.complete(window.ticket, Err(failure), window.cost);
                        }
                        let error = if stalled {
                            FtpError::limit(BrowserLimitReason::Backpressure)
                        } else {
                            FtpError {
                                detail: FtpDetail::InvalidDemand,
                                ..FtpError::limit(BrowserLimitReason::ResidentCapacity)
                            }
                        };
                        self.phase = Phase::Terminal(self.terminal(
                            error,
                            Some(streaming.control),
                            ControlPhase::TransferOpen,
                        ));
                        continue;
                    }
                    match self.stream(streaming, demand).await {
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
                    }
                }
            }
        }
    }

    async fn finish(mut self, reason: FinishReason) -> DriverSettlement<Self::Continuation> {
        self.record(|facts| facts.cleanup.finish_reason = Some(reason));
        let (control, phase) = match std::mem::replace(&mut self.phase, Phase::Settling) {
            Phase::Ready | Phase::Settling => (None, ControlPhase::Idle),
            Phase::Streaming(mut streaming) => {
                // The core stopped polling before a terminal step.
                streaming.transfer.close_data();
                if let Some(window) = streaming.window.take() {
                    let failure = FtpError::stopped(StopReason::Cancelled).browser_failure();
                    let _ = self.complete(window.ticket, Err(failure), window.cost);
                }
                (Some(streaming.control), ControlPhase::TransferOpen)
            }
            Phase::Terminal(terminal) => (terminal.control, terminal.phase),
        };
        // The credential owner is a local value: dropping it is its release.
        drop(self.grant.take());
        self.record(|facts| facts.cleanup.control_phase = Some(phase));
        if let Some(mut control) = control {
            let shared = Arc::clone(&self.shared);
            let guard = Guard::cleanup(&*shared.clock, self.slice.cleanup.deadline);
            let synced = self.settle_control(&mut control, phase, &guard).await;
            // Never reused: even a synced connection only ends with QUIT.
            let quit = if synced {
                self.admit_cleanup(CleanupAction::CloseOwnedChannel)
            } else {
                None
            };
            match quit {
                Some(ticket) => {
                    let (code, bytes) = control.quit(&guard).await;
                    self.complete_cleanup(ticket, bytes);
                    self.record(|facts| facts.cleanup.quit_reply = code);
                }
                None => {
                    drop(control);
                    self.record(|facts| facts.cleanup.retired_without_quit = true);
                }
            }
        }
        // Both sockets are closed: only now does the connection permit return.
        drop(self.reservations.take());
        let mut total = self.preparation_cost;
        add_cost(&mut total, self.cost);
        add_cost(&mut total, self.cleanup_cost);
        let facts = SettlementFacts {
            enumeration: self.end.clone(),
            projection: ProjectionSettlement::Pending,
            resources: ResourceSettlement::Released,
            live: LiveResources::default(),
            cost: total,
        };
        let settlement: Settlement = self.authority.settle_operation(self.slice.id, facts);
        self.record(|facts| facts.cleanup.settled = true);
        DriverSettlement {
            settlement,
            continuation: None,
        }
    }
}
