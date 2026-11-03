//! Driver unit tests against the scripted fake server (no containers).
//! Evidence class: design correctness of the client and its contract
//! adapter; server interoperability is the container harness.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustls::HandshakeKind;
use rustls::pki_types::{CertificateDer, ServerName};

use super::control::PassiveMode;
use super::evidence::DataEnd;
use super::failure::{DataEndKind, FtpDetail, FtpStep, ReplyBound};
use super::fake_server::{self, DataEndMode, FakeServer, PASSWORD, Script};
use super::test_pki::unrelated_ca;
use super::tls::sha256;
use super::transfer::ControlPhase;
use super::*;
use crate::workspace_browser::contract::PreparationRetryOrigin;
use crate::workspace_browser::contract::{
    AccessAction, AuthorityId, BatchDemand, CleanupAction, CleanupAllowance, CleanupDispatchId,
    CleanupLimits, CleanupTicket, CompletenessBasis, CompletionDecision, CountAndBytes,
    DirectoryBindingEpoch, DispatchId, DispatchTicket, DriverStep, EnumerationEndEvidence,
    FinishReason, MountAuthorityEpoch, NameBindingProbe, NameBindingProbeBatch, NamespaceOperation,
    NativeEntry, NativeObservationSequence, NativeOwner, ObservationEvidence,
    ObservationGeneration, ObservationInterval, ObservedResult, OwnerDocumentEpoch, OwnerId,
    PassId, PolicyEpoch, ProbeKind, ProbeLimits, RawKey, RawName, RefusedResult, RegisteredTicket,
    RequestIntent, RequestOutcome, ResourceSettlement, Settlement, SettlementFacts, SliceLimits,
    StopHandle, StopReason, TicketRefusal, validate_registered_ticket,
};
use crate::workspace_browser::wire::{
    BrowserEntryKind, BrowserFacet, BrowserInterest, BrowserQuery, BrowserRootId, BrowserSort,
};

// ---------------------------------------------------------------- fixtures

pub(super) fn binding() -> BindingRevision {
    BindingRevision {
        connection: "ftp-connection".into(),
        revision: "revision-1".into(),
        binding: "binding-1".into(),
        endpoint: "ftps-endpoint".into(),
        trust_epoch: 1,
    }
}

pub(super) fn directory_binding(locator: &[u8]) -> DirectoryBinding {
    DirectoryBinding {
        expected_identity: None,
        owner: NativeOwner {
            window: OwnerId(1),
            document: OwnerDocumentEpoch(1),
        },
        root: BrowserRootId("ftp-root".into()),
        mount_epoch: MountAuthorityEpoch(1),
        directory_epoch: DirectoryBindingEpoch::after(0).unwrap(),
        locator: locator.to_vec(),
    }
}

pub(super) fn slice_limits() -> SliceLimits {
    SliceLimits {
        connect: Duration::from_secs(5),
        handshake_input_bytes: 8 * 1024 * 1024,
        logical_requests: 8,
        physical_attempts: 8,
        batches: 4_096,
        entries: 2_000_000,
        source_bytes: 1 << 30,
        retained_bytes: 16 * 1024 * 1024,
        wall: Duration::from_secs(60),
    }
}

pub(super) fn preparation(
    id: u64,
    locator: &[u8],
    epoch: CapabilityEpoch,
    limits: SliceLimits,
) -> PreparationRequest {
    let directory = directory_binding(locator);
    PreparationRequest {
        native_retry_origin: PreparationRetryOrigin::None,
        id: OperationId(id),
        owner: directory.owner.clone(),
        pass: PassId(id),
        binding: Some(binding()),
        directory,
        scope: NativeScope::Directory,
        query: BrowserQuery {
            sort: BrowserSort::SourceOrder,
            name_filter: None,
        },
        purpose: OperationPurpose::InitialEnumeration,
        limits,
        // Fixture cleanup quote, not a D8 selection.
        cleanup: CleanupLimits {
            calls: 8,
            bytes: 64 * 1024,
            tasks: 1,
            grace: Duration::from_secs(5),
        },
        capability_epoch: epoch,
        policy_epoch: PolicyEpoch(1),
        completion_rule: FTPS_COMPLETION_RULE,
        acquisition: BrowserLeaseAcquisition::FreshPerOperation,
        scheduling_class: BrowserInterest::VisibleDirectory,
        reservation_deadline: Tick(u64::MAX),
    }
}

pub(super) struct StaticCredentials {
    pub user: Vec<u8>,
    pub password: Vec<u8>,
    pub available: bool,
    /// Every `acquire` (a secret read) and `admit_first_contact` call.
    pub acquisitions: Arc<std::sync::atomic::AtomicUsize>,
    pub first_contact_admissions: Arc<std::sync::atomic::AtomicUsize>,
}

impl StaticCredentials {
    pub(super) fn new(password: &[u8]) -> Self {
        Self {
            user: b"spike".to_vec(),
            password: password.to_vec(),
            available: true,
            acquisitions: Arc::default(),
            first_contact_admissions: Arc::default(),
        }
    }
}

impl FtpCredentialSource for StaticCredentials {
    async fn admit_first_contact(&self, binding: &BindingRevision) -> Result<(), BrowserFailure> {
        self.first_contact_admissions
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if binding != &super::tests::binding() {
            return Err(BrowserFailure {
                qualification_reason: None,
                omissions: Default::default(),
                code: BrowserErrorCode::ContinuationInvalid,
                limiting_axis: None,
            });
        }
        Ok(())
    }

    async fn acquire(&self, binding: &BindingRevision) -> Result<FtpCredentials, BrowserFailure> {
        self.acquisitions
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if !self.available || binding != &super::tests::binding() {
            return Err(BrowserFailure {
                qualification_reason: None,
                omissions: Default::default(),
                code: BrowserErrorCode::CredentialUnavailable,
                limiting_axis: None,
            });
        }
        Ok(FtpCredentials::new(
            self.user.clone(),
            self.password.clone(),
        ))
    }
}

fn duplicate(ticket: &DispatchTicket) -> DispatchTicket {
    DispatchTicket {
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

#[derive(Default)]
pub(super) struct AuthorityState {
    deliveries: usize,
    dispatches: HashMap<u64, RegisteredTicket<DispatchTicket>>,
    cleanups: HashMap<u64, RegisteredTicket<CleanupTicket>>,
    pub actions: Vec<AccessAction>,
    pub outcomes: Vec<RequestOutcome>,
    pub cleanup_actions: Vec<CleanupAction>,
    pub settled: Vec<SettlementFacts>,
    pub refuse_completions_after: Option<usize>,
    pub refuse_cleanup: bool,
    /// An owner the authority itself keeps through the next settlement.
    pub retain_on_settle: Option<AuthorityRetained>,
    sequence: u64,
}

/// An owner the authority returns as its own `remaining`; records its drop.
pub(super) struct AuthorityRetained {
    pub live: LiveResources,
    pub dropped: Arc<AtomicBool>,
}

impl RetainedOwnership for AuthorityRetained {
    fn live_resources(&self) -> LiveResources {
        self.live
    }
}

impl Drop for AuthorityRetained {
    fn drop(&mut self) {
        self.dropped.store(true, AtomicOrdering::SeqCst);
    }
}

/// A registry-backed authority: unique ids, exact frozen facts and single
/// consumption, as the contract requires of the real one.
pub(super) struct TestAuthority {
    clock: Arc<dyn BrowserClock>,
    next: AtomicU64,
    pub state: Mutex<AuthorityState>,
}

impl TestAuthority {
    pub(super) fn new(clock: Arc<dyn BrowserClock>) -> Arc<Self> {
        Arc::new(Self {
            clock,
            next: AtomicU64::new(1),
            state: Mutex::new(AuthorityState::default()),
        })
    }

    pub(super) fn state(&self) -> std::sync::MutexGuard<'_, AuthorityState> {
        self.state.lock().unwrap()
    }

    fn open_dispatches(&self) -> usize {
        self.state()
            .dispatches
            .values()
            .filter(|ticket| !ticket.consumed)
            .count()
    }
}

impl OperationAuthority for TestAuthority {
    fn clock(&self) -> &dyn crate::workspace_browser::contract::BrowserClock {
        &*self.clock
    }
    fn admit_delivery(&self, ticket: &DispatchTicket) -> Result<(), Box<RefusedResult>> {
        if {
            let mut state = self.state();
            let valid = validate_registered_ticket(state.dispatches.get(&ticket.id.0), ticket)
                .is_ok()
                && !state
                    .refuse_completions_after
                    .is_some_and(|after| state.outcomes.len() + state.deliveries >= after);
            state.deliveries += usize::from(valid);
            valid
        } && self.clock().now() < ticket.deadline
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
        operation: &crate::workspace_browser::contract::OperationSlice,
        intent: RequestIntent,
    ) -> Result<DispatchTicket, BrowserFailure> {
        let id = self.next.fetch_add(1, AtomicOrdering::SeqCst);
        let ticket = DispatchTicket {
            id: DispatchId(id),
            authority: AuthorityId(1),
            operation: operation.id,
            owner: operation.owner.clone(),
            directory_epoch: operation.directory.directory_epoch,
            capability_epoch: operation.capability_epoch,
            generation: operation.generation.map(|generation| generation.id),
            dispatched_at: self.clock.now(),
            deadline: intent.requested_deadline,
            rule: operation.completion_rule,
        };
        let mut state = self.state();
        state.actions.push(intent.action);
        state.dispatches.insert(
            id,
            RegisteredTicket {
                facts: duplicate(&ticket),
                consumed: false,
            },
        );
        Ok(ticket)
    }

    fn complete_request(
        &self,
        ticket: DispatchTicket,
        outcome: RequestOutcome,
    ) -> CompletionDecision {
        let mut state = self.state();
        if let Err(refusal) =
            validate_registered_ticket(state.dispatches.get(&ticket.id.0), &ticket)
        {
            return CompletionDecision::InvalidTicket(refusal);
        }
        state.dispatches.get_mut(&ticket.id.0).unwrap().consumed = true;
        let refuse = state
            .refuse_completions_after
            .is_some_and(|after| state.outcomes.len() >= after);
        let cost = outcome.cost;
        let result = outcome.result.clone();
        state.outcomes.push(outcome);
        if refuse {
            return CompletionDecision::Refused(RefusedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                failure: BrowserFailure {
                    qualification_reason: None,
                    omissions: Default::default(),
                    code: BrowserErrorCode::Revoked,
                    limiting_axis: None,
                },
                cost,
            });
        }
        if let Err(failure) = result {
            return CompletionDecision::Refused(RefusedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                failure,
                cost,
            });
        }
        state.sequence += 1;
        CompletionDecision::Observed(ObservedResult {
            operation: ticket.operation,
            dispatch: ticket.id,
            evidence: ObservationEvidence {
                interval: ObservationInterval {
                    start: ticket.dispatched_at,
                    end: self.clock.now(),
                },
                native_sequence: NativeObservationSequence(state.sequence),
                entry_generation: None,
                directory_epoch: ticket.directory_epoch,
                capability_epoch: ticket.capability_epoch,
            },
        })
    }

    fn admit_cleanup(
        &self,
        operation: OperationId,
        action: CleanupAction,
    ) -> Result<CleanupTicket, BrowserFailure> {
        let mut state = self.state();
        if state.refuse_cleanup {
            return Err(BrowserFailure {
                qualification_reason: None,
                omissions: Default::default(),
                code: BrowserErrorCode::Limit,
                limiting_axis: Some(BrowserLimitReason::QuarantineCapacity),
            });
        }
        let id = self.next.fetch_add(1, AtomicOrdering::SeqCst);
        let ticket = || CleanupTicket {
            id: CleanupDispatchId(id),
            authority: AuthorityId(1),
            operation,
            action,
            allowance: CleanupAllowance {
                calls: 8,
                bytes: 64 * 1024,
                tasks: 1,
                deadline: Tick(u64::MAX),
            },
        };
        state.cleanup_actions.push(action);
        state.cleanups.insert(
            id,
            RegisteredTicket {
                facts: ticket(),
                consumed: false,
            },
        );
        Ok(ticket())
    }

    fn complete_cleanup(
        &self,
        ticket: CleanupTicket,
        _cost: WorkCost,
    ) -> Result<(), TicketRefusal> {
        let mut state = self.state();
        validate_registered_ticket(state.cleanups.get(&ticket.id.0), &ticket)?;
        state.cleanups.get_mut(&ticket.id.0).unwrap().consumed = true;
        Ok(())
    }

    fn settle_operation(
        &self,
        operation: OperationId,
        facts: SettlementFacts,
        remaining: Option<Box<dyn RetainedOwnership>>,
    ) -> Settlement {
        let mut state = self.state();
        state.settled.push(facts.clone());
        let authority_owner = state
            .retain_on_settle
            .take()
            .map(|owner| Box::new(owner) as Box<dyn RetainedOwnership>);
        let remaining =
            crate::workspace_browser::contract::combine_owners(authority_owner, remaining);
        Settlement {
            operation,
            facts,
            remaining,
        }
    }
}

pub(super) struct Fixture {
    pub max_operations: usize,
    pub server: FakeServer,
    pub driver: FtpDriver<StaticCredentials>,
    pub authority: Arc<TestAuthority>,
    pub clock: Arc<dyn BrowserClock>,
}

pub(super) struct Config {
    pub trust: Option<FtpsTrust>,
    pub tls_name: Option<&'static str>,
    pub passive: PassivePolicy,
    pub max_operations: usize,
    pub tls: TlsProfile,
    pub password: &'static [u8],
    pub limits: FtpProtocolLimits,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            trust: None,
            tls_name: None,
            passive: PassivePolicy::EpsvThenPasv,
            max_operations: 2,
            tls: TlsProfile::default(),
            password: PASSWORD,
            limits: FtpProtocolLimits::prototype(),
        }
    }
}

pub(super) async fn setup(script: Script, config: Config) -> Fixture {
    let mode = if script.implicit {
        FtpsMode::Implicit
    } else {
        FtpsMode::Explicit
    };
    let server = fake_server::start(script).await;
    let mut endpoint =
        FtpsEndpoint::new(&server.addr.ip().to_string(), server.addr.port(), mode).unwrap();
    endpoint.tls_name = ServerName::try_from(config.tls_name.unwrap_or("localhost"))
        .unwrap()
        .to_owned();
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let trust = config
        .trust
        .unwrap_or_else(|| FtpsTrust::Roots(vec![server.pki.ca.clone()]));
    let driver = FtpDriver::new(
        FtpDriverConfig {
            mlst_root_probe: false,
            endpoint,
            reporter: None,
            trust,
            binding: binding(),
            capability_epoch: CapabilityEpoch(10),
            limits: config.limits,
            passive: config.passive,
            max_operations: config.max_operations,
            tls: config.tls,
        },
        StaticCredentials::new(config.password),
        Arc::clone(&clock),
    )
    .unwrap();
    let authority = TestAuthority::new(Arc::clone(&clock));
    Fixture {
        max_operations: config.max_operations,
        server,
        driver,
        authority,
        clock,
    }
}

pub(super) enum Terminal {
    End(Box<EnumerationEndEvidence>),
    Failed(BrowserFailure),
    Stopped,
}

impl Terminal {
    fn failure(&self) -> Option<BrowserErrorCode> {
        match self {
            Self::Failed(failure) => Some(failure.code),
            _ => None,
        }
    }
}

pub(super) struct Run {
    pub entries: Vec<NativeEntry>,
    pub batches: usize,
    pub terminal: Terminal,
    pub settlement: Settlement,
    pub facts: FtpOperationFacts,
}

pub(super) fn demand(entries: usize) -> BatchDemand {
    BatchDemand {
        entries,
        retained_bytes: 4 * 1024 * 1024,
        backpressure_budget: Duration::from_millis(u64::MAX),
    }
}

/// prepare → begin → next… → finish; optionally stop after N batches.
pub(super) async fn drive(
    fixture: &Fixture,
    request: PreparationRequest,
    batch_entries: usize,
    stop_after_batches: Option<usize>,
) -> Run {
    let stop = fixture.driver.new_stop_handle(request.id);
    let prepared = fixture.driver.prepare(request, stop.clone()).await.unwrap();
    let mut operation = fixture
        .driver
        .begin(
            prepared.into_operation().unwrap(),
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop.clone(),
            fixture.authority.clone(),
        )
        .unwrap();
    let diagnostics = operation.diagnostics();
    let mut entries = Vec::new();
    let mut batches = 0;
    let terminal = loop {
        match operation.next(demand(batch_entries)).await {
            DriverStep::Batch(batch) => {
                batches += 1;
                assert!(batch.entries.len() <= batch_entries);
                assert_eq!(batch.basis, CompletenessBasis::ServerReported);
                entries.extend(batch.entries);
                if stop_after_batches == Some(batches) {
                    stop.request_stop(StopReason::Cancelled);
                }
            }
            DriverStep::End(end) => break Terminal::End(Box::new(end)),
            DriverStep::Failed(failure) => break Terminal::Failed(failure),
            DriverStep::Stopped => break Terminal::Stopped,
            DriverStep::Directory(_)
            | DriverStep::Capability(_)
            | DriverStep::Probe { .. }
            | DriverStep::ProbesFinished { .. } => unreachable!(),
        }
    };
    let reason = match &terminal {
        Terminal::End(_) => FinishReason::End,
        Terminal::Failed(failure) => FinishReason::Failed(failure.clone()),
        Terminal::Stopped => FinishReason::Stopped(StopReason::Cancelled),
    };
    let raw = operation.finish(reason).await.settlement;
    let settlement = fixture
        .authority
        .settle_operation(raw.operation, raw.facts, raw.remaining);
    let facts = diagnostics.lock().unwrap().clone();
    Run {
        entries,
        batches,
        terminal,
        settlement,
        facts,
    }
}

async fn list(fixture: &Fixture, id: u64) -> Run {
    let epoch = fixture.driver.capability_epoch();
    drive(
        fixture,
        preparation(id, b"/dir", epoch, slice_limits()),
        1024,
        None,
    )
    .await
}

fn names(entries: &[NativeEntry]) -> Vec<&[u8]> {
    entries.iter().map(|entry| entry.key.name.bytes()).collect()
}

/// The first `count` names of `large_listing`, in order.
fn listing_prefix(count: usize) -> Vec<Vec<u8>> {
    (0..count)
        .map(|index| format!("f{index:08}").into_bytes())
        .collect()
}

fn large_listing(entries: usize) -> Vec<u8> {
    let mut listing = Vec::with_capacity(entries * 40);
    for index in 0..entries {
        listing.extend_from_slice(format!("type=file;size={index}; f{index:08}\r\n").as_bytes());
    }
    listing
}

/// The settlement released every resource and the server saw the
/// connection close; the permit is available again.
async fn assert_released(fixture: &Fixture, run: &Run) {
    assert_eq!(run.settlement.facts.resources, ResourceSettlement::Released);
    assert_eq!(run.settlement.facts.live, LiveResources::default());
    assert!(run.settlement.remaining.is_none());
    assert!(
        fixture.server.wait_idle().await,
        "control session still open"
    );
    assert_eq!(fixture.authority.open_dispatches(), 0, "unconsumed ticket");
    assert_eq!(
        fixture.driver.shared.permits.available_permits(),
        fixture.max_operations,
        "the connection permit was not returned"
    );
}

// ------------------------------------------------------------------- tests

#[tokio::test]
async fn backpressure_failure_preserves_cumulative_omissions() {
    let fixture = setup(
        Script {
            listing: b"type=file; oversized\r\ntype=file; a\r\n".to_vec(),
            ..Script::default()
        },
        Config {
            limits: FtpProtocolLimits {
                name_bytes: 1,
                ..FtpProtocolLimits::prototype()
            },
            ..Config::default()
        },
    )
    .await;
    let (mut op, _) = begin_listing(&fixture, slice_limits()).await;
    let demand = BatchDemand {
        backpressure_budget: Duration::from_millis(1),
        ..demand(1)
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
async fn proposed_v1_prepares_and_delivers_an_ftps_window() {
    use crate::workspace_browser::contract::{BrowserPolicy, EndpointKind};
    let resolved = crate::workspace_browser::policy::Policy::resolve(&BrowserPolicy::proposed_v1(
        PolicyEpoch(1),
    ))
    .unwrap();
    let limits = FtpProtocolLimits::from_policy(&resolved).unwrap();
    assert!(limits.batch_entries <= resolved.projection.native_batch.count);
    assert!(limits.locator_depth <= resolved.locators.depth);
    let fixture = setup(
        Script::default(),
        Config {
            limits,
            ..Config::default()
        },
    )
    .await;
    let (limits, cleanup) = resolved.source_limits(EndpointKind::Ftps);
    let mut requested = preparation(1, b"/dir", fixture.driver.capability_epoch(), limits);
    requested.cleanup = cleanup;
    let run = drive(
        &fixture,
        requested,
        resolved.projection.native_batch.count,
        None,
    )
    .await;
    assert!(run.batches > 0);
    assert!(matches!(run.terminal, Terminal::End(_)));
    assert_released(&fixture, &run).await;
}

#[tokio::test]
async fn a_failed_data_tls_handshake_charges_the_original_mlsd_ticket() {
    let fixture = setup(
        Script {
            invalid_data_tls: true,
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let run = list(&fixture, 1).await;
    assert!(matches!(run.terminal, Terminal::Failed(_)));
    {
        let state = fixture.authority.state();
        let index = state
            .actions
            .iter()
            .position(|action| *action == AccessAction::Enumerate)
            .unwrap();
        assert!(
            state.outcomes[index].cost.source_bytes >= 4101,
            "the failed data handshake must survive in the MLSD outcome: {:?}",
            state.outcomes[index].cost
        );
    }
    assert_released(&fixture, &run).await;
}

#[tokio::test]
async fn one_mlsd_ticket_respects_the_slice_batch_limit() {
    let fixture = setup(Script::default(), Config::default()).await;
    let mut limits = slice_limits();
    limits.batches = 1;
    let run = drive(
        &fixture,
        preparation(1, b"/dir", fixture.driver.capability_epoch(), limits),
        1,
        None,
    )
    .await;
    assert_eq!(run.batches, 1);
    let Terminal::Failed(failure) = &run.terminal else {
        panic!("a bounded MLSD must require a fresh traversal")
    };
    assert_eq!(failure.limiting_axis, Some(BrowserLimitReason::Requests));
    assert_eq!(
        fixture
            .authority
            .state()
            .actions
            .iter()
            .filter(|action| **action == AccessAction::Enumerate)
            .count(),
        1
    );
    {
        let state = fixture.authority.state();
        let index = state
            .actions
            .iter()
            .position(|action| *action == AccessAction::Enumerate)
            .unwrap();
        let outcome = &state.outcomes[index];
        assert_eq!(outcome.cost.entries, 1);
        assert!(outcome.cost.source_bytes > 0);
        assert_eq!(
            outcome.result.as_ref().unwrap_err().limiting_axis,
            Some(BrowserLimitReason::Requests)
        );
    }
    assert_released(&fixture, &run).await;
}

#[tokio::test]
async fn explicit_mlsd_lists_raw_names_over_a_resumed_data_session() {
    let fixture = setup(Script::default(), Config::default()).await;
    let run = list(&fixture, 1).await;
    let Terminal::End(end) = &run.terminal else {
        panic!("{:?}", run.facts.failure)
    };
    assert_eq!(names(&run.entries), vec![&b"a.txt"[..], &b"sub"[..]]);
    assert_eq!(run.entries[0].kind, BrowserEntryKind::File);
    assert_eq!(run.entries[0].size, Some(3));
    assert!(run.entries[0].modified.is_some());
    assert_eq!(run.entries[1].kind, BrowserEntryKind::Directory);
    assert_eq!(
        end.signal,
        CompletionSignal::AuthenticatedTlsCloseAndControlCompletion
    );
    assert_eq!(end.basis, CompletenessBasis::ServerReported);
    assert_eq!(
        end.completed_basis(),
        Some(CompletenessBasis::ServerReported)
    );
    assert_eq!(end.consistency, PageConsistency::TraversalObservation);
    assert_eq!(run.settlement.facts.enumeration.as_ref(), Some(&**end));
    assert_eq!(run.facts.transfer.data_end, Some(DataEnd::TlsCloseNotify));
    assert_eq!(
        run.facts.transfer.data_tls.and_then(|tls| tls.handshake),
        Some(HandshakeKind::Resumed)
    );
    assert_eq!(run.facts.transfer.passive.mode, Some(PassiveMode::Epsv));
    assert_eq!(run.facts.cleanup.quit_reply, Some(221));
    let cost = run.settlement.facts.cost;
    assert_eq!(
        (
            cost.authentications,
            cost.logical_requests,
            cost.physical_attempts
        ),
        (1, 2, 2)
    );
    assert_eq!(cost.entries, 2);
    assert!(cost.source_bytes > 0);
    assert_eq!(
        fixture.authority.state().actions,
        vec![AccessAction::Authenticate, AccessAction::Enumerate]
    );
    let log = fixture.server.commands();
    assert_eq!(
        &log[..8],
        [
            "AUTH TLS",
            "<control TLS established>",
            "PBSZ 0",
            "PROT P",
            "USER spike",
            "PASS <expected>",
            "FEAT",
            "EPSV",
        ]
    );
    assert!(log.contains(&"MLSD /dir".to_string()));
    assert!(log.contains(&"<data TLS resumed=true>".to_string()));
    assert_eq!(log.iter().filter(|line| *line == "QUIT").count(), 1);
    assert_released(&fixture, &run).await;
}

#[tokio::test]
async fn implicit_ftps_lists_without_auth_tls() {
    let fixture = setup(
        Script {
            implicit: true,
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let run = list(&fixture, 1).await;
    assert!(matches!(run.terminal, Terminal::End(_)));
    let log = fixture.server.commands();
    assert_eq!(&log[..3], ["<control TLS established>", "PBSZ 0", "PROT P"]);
    assert!(!log.iter().any(|line| line == "AUTH TLS"));
    assert_released(&fixture, &run).await;
}

#[tokio::test]
async fn a_refused_auth_tls_never_sends_credentials_or_falls_back() {
    let fixture = setup(
        Script {
            auth_reply: b"500 AUTH not understood\r\n",
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let epoch = fixture.driver.capability_epoch();
    let run = list(&fixture, 1).await;
    assert_eq!(
        run.terminal.failure(),
        Some(BrowserErrorCode::UnsupportedPath)
    );
    assert!(!run.facts.establish.user_sent);
    assert_eq!(run.settlement.facts.cost.authentications, 0);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(fixture.server.commands(), vec!["AUTH TLS".to_string()]);
    assert_eq!(
        fixture.driver.qualification_finding(),
        Some(FtpQualificationFinding::TlsRefused)
    );
    assert_eq!(
        fixture.driver.capability_epoch(),
        epoch,
        "only the core mints capability epochs"
    );
    assert_released(&fixture, &run).await;
}

#[tokio::test]
async fn plaintext_injected_after_234_is_refused_before_tls() {
    let fixture = setup(
        Script {
            inject_after_auth: b"230 injected before TLS\r\n",
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let run = list(&fixture, 1).await;
    assert_eq!(run.terminal.failure(), Some(BrowserErrorCode::Protocol));
    assert_eq!(
        run.facts.failure.unwrap().detail,
        FtpDetail::PlaintextAfterAuthTls
    );
    assert!(!fixture.server.sent_credentials());
}

#[tokio::test]
async fn a_refused_prot_p_fails_before_credentials() {
    let fixture = setup(
        Script {
            prot_reply: b"536 PROT P not supported\r\n",
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let run = list(&fixture, 1).await;
    assert_eq!(
        run.terminal.failure(),
        Some(BrowserErrorCode::UnsupportedPath)
    );
    assert!(!fixture.server.sent_credentials());
    assert!(!run.facts.establish.data_protection_accepted);
    assert_eq!(
        fixture.driver.qualification_finding(),
        Some(FtpQualificationFinding::DataProtectionRefused)
    );
    // No session object exists before sign-in completes: only the socket closes.
    assert_eq!(run.facts.cleanup.quit_reply, None);
    assert_released(&fixture, &run).await;
}

#[tokio::test]
async fn untrusted_certificates_fail_before_credentials_and_await_repair() {
    let wrong_pin = FtpsTrust::PinnedLeafSha256([7; 32]);
    let wrong_ca = FtpsTrust::Roots(vec![unrelated_ca()]);
    for (trust, name) in [
        (Some(wrong_ca), None),
        (None, Some("not-the-server.test")),
        (Some(wrong_pin), None),
    ] {
        let fixture = setup(
            Script::default(),
            Config {
                trust,
                tls_name: name,
                ..Config::default()
            },
        )
        .await;
        let run = list(&fixture, 1).await;
        assert_eq!(run.terminal.failure(), Some(BrowserErrorCode::TrustChanged));
        assert_eq!(
            BrowserErrorCode::TrustChanged.recovery(),
            crate::workspace_browser::wire::BrowserRecovery::AwaitTrustRepair
        );
        assert!(matches!(
            run.facts.failure.unwrap().detail,
            FtpDetail::Certificate(FtpStep::ControlTls)
        ));
        assert_eq!(
            run.entries.len(),
            0,
            "a trust failure is not an empty directory"
        );
        assert_eq!(run.settlement.facts.cost.authentications, 0);
        assert!(!fixture.server.sent_credentials());
    }
    // The exact leaf pin is accepted (name and validity are not consulted).
    let fixture_pinned = {
        let server = fake_server::start(Script::default()).await;
        let pin = sha256(server.pki.leaf.as_ref());
        let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
        let mut endpoint =
            FtpsEndpoint::new("127.0.0.1", server.addr.port(), FtpsMode::Explicit).unwrap();
        endpoint.tls_name = ServerName::try_from("pinned.invalid").unwrap().to_owned();
        let driver = FtpDriver::new(
            FtpDriverConfig {
                mlst_root_probe: false,
                endpoint,
                reporter: None,
                trust: FtpsTrust::PinnedLeafSha256(pin),
                binding: binding(),
                capability_epoch: CapabilityEpoch(1),
                limits: FtpProtocolLimits::prototype(),
                passive: PassivePolicy::EpsvThenPasv,
                max_operations: 1,
                tls: TlsProfile::default(),
            },
            StaticCredentials::new(PASSWORD),
            Arc::clone(&clock),
        )
        .unwrap();
        let authority = TestAuthority::new(Arc::clone(&clock));
        Fixture {
            max_operations: 1,
            server,
            driver,
            authority,
            clock,
        }
    };
    let run = list(&fixture_pinned, 2).await;
    assert!(matches!(run.terminal, Terminal::End(_)));
}

/// Every leaf decision the verifier reports (WP11b observation seam).
#[derive(Default)]
pub(super) struct RecordedCertificates(pub Mutex<Vec<(ObservedCertificate, CertificateDecision)>>);

impl FtpsCertificateReporter for RecordedCertificates {
    fn report_certificate(&self, observed: &ObservedCertificate, decision: CertificateDecision) {
        self.0.lock().unwrap().push((observed.clone(), decision));
    }
}

impl RecordedCertificates {
    fn decisions(&self) -> Vec<(CertificateDecision, [u8; 32])> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .map(|(observed, decision)| (*decision, observed.sha256))
            .collect()
    }
}

/// A Driver over a fresh fake server whose trust depends on that server's
/// runtime certificate, with every leaf decision recorded.
async fn reporting_fixture(
    script: Script,
    trust: impl FnOnce(&FakeServer) -> FtpsTrust,
    reports: Arc<RecordedCertificates>,
) -> Fixture {
    reporting_fixture_with(script, trust, reports, StaticCredentials::new(PASSWORD)).await
}

/// `reporting_fixture` with the caller's credential source (its counters).
async fn reporting_fixture_with(
    script: Script,
    trust: impl FnOnce(&FakeServer) -> FtpsTrust,
    reports: Arc<RecordedCertificates>,
    credentials: StaticCredentials,
) -> Fixture {
    let mode = if script.implicit {
        FtpsMode::Implicit
    } else {
        FtpsMode::Explicit
    };
    let server = fake_server::start(script).await;
    let trust = trust(&server);
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let endpoint = FtpsEndpoint::new("127.0.0.1", server.addr.port(), mode).unwrap();
    let driver = FtpDriver::new(
        FtpDriverConfig {
            mlst_root_probe: false,
            endpoint,
            reporter: Some(reports),
            trust,
            binding: binding(),
            capability_epoch: CapabilityEpoch(1),
            limits: FtpProtocolLimits::prototype(),
            passive: PassivePolicy::EpsvThenPasv,
            max_operations: 1,
            tls: TlsProfile::default(),
        },
        credentials,
        Arc::clone(&clock),
    )
    .unwrap();
    let authority = TestAuthority::new(Arc::clone(&clock));
    Fixture {
        max_operations: 1,
        server,
        driver,
        authority,
        clock,
    }
}

/// WP11b first contact and certificate change: the leaf is refused at the
/// control handshake and reported with its exact pin and readable facts,
/// before `USER`/`PASS`, once its handshake signature verified. Only `AUTH
/// TLS` (explicit) and the TLS ClientHello reached the server as commands
/// (the server never completed its handshake); first contact acquired no
/// credential (WP11b review P2-6); a resumed data connection reports
/// nothing more.
#[tokio::test]
async fn first_contact_and_changed_certificates_are_reported_before_any_credential() {
    for implicit in [false, true] {
        let script = Script {
            implicit,
            ..Script::default()
        };
        let reports = Arc::new(RecordedCertificates::default());
        let credentials = StaticCredentials::new(PASSWORD);
        let (acquisitions, admissions) = (
            Arc::clone(&credentials.acquisitions),
            Arc::clone(&credentials.first_contact_admissions),
        );
        let fixture = reporting_fixture_with(
            script.clone(),
            |_| FtpsTrust::Unpinned,
            reports.clone(),
            credentials,
        )
        .await;
        let leaf = sha256(fixture.server.pki.leaf.as_ref());
        let run = list(&fixture, 1).await;
        assert_eq!(run.terminal.failure(), Some(BrowserErrorCode::TrustChanged));
        assert!(matches!(
            run.facts.failure.unwrap().detail,
            FtpDetail::Certificate(FtpStep::ControlTls)
        ));
        assert!(!fixture.server.sent_credentials());
        assert_eq!(run.settlement.facts.cost.authentications, 0);
        let expected: &[&str] = if implicit { &[] } else { &["AUTH TLS"] };
        assert_eq!(fixture.server.commands(), expected, "implicit={implicit}");
        assert_eq!(
            acquisitions.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "first contact never reads a credential"
        );
        assert_eq!(
            admissions.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "first contact is admitted without a secret"
        );
        assert_eq!(
            reports.decisions(),
            [(CertificateDecision::FirstContact, leaf)]
        );
        let observed = reports.0.lock().unwrap()[0].0.clone();
        assert_eq!(observed.facts.subject.as_deref(), Some("CN=localhost"));
        assert_eq!(
            observed.facts.issuer.as_deref(),
            Some("CN=Prisena FTPS test CA")
        );
        assert!(
            observed
                .facts
                .alternative_names
                .contains(&"DNS:localhost".to_owned())
        );
        assert_released(&fixture, &run).await;

        // Pinned to that exact leaf: it matches once (the data connection
        // resumes the control session) and the listing completes.
        let reports = Arc::new(RecordedCertificates::default());
        let pinned = reporting_fixture(
            script.clone(),
            |server| FtpsTrust::PinnedLeafSha256(sha256(server.pki.leaf.as_ref())),
            reports.clone(),
        )
        .await;
        let pin = sha256(pinned.server.pki.leaf.as_ref());
        let run = list(&pinned, 2).await;
        assert!(
            matches!(run.terminal, Terminal::End(_)),
            "implicit={implicit}"
        );
        assert_eq!(reports.decisions(), [(CertificateDecision::Matched, pin)]);
        assert_released(&pinned, &run).await;

        // A renewal is a change: another pin refuses the presented leaf.
        let reports = Arc::new(RecordedCertificates::default());
        let renewed = reporting_fixture(
            script,
            |_| FtpsTrust::PinnedLeafSha256([0x5a; 32]),
            reports.clone(),
        )
        .await;
        let presented = sha256(renewed.server.pki.leaf.as_ref());
        let run = list(&renewed, 3).await;
        assert_eq!(run.terminal.failure(), Some(BrowserErrorCode::TrustChanged));
        assert!(!renewed.server.sent_credentials());
        assert_eq!(
            reports.decisions(),
            [(CertificateDecision::Changed, presented)]
        );
        assert_released(&renewed, &run).await;
    }
}

#[tokio::test]
async fn pasv_dials_the_control_peer_never_the_advertised_host() {
    let fixture = setup(
        Script {
            epsv: false,
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let run = list(&fixture, 1).await;
    assert!(matches!(run.terminal, Terminal::End(_)));
    let passive = run.facts.transfer.passive;
    assert_eq!(passive.mode, Some(PassiveMode::Pasv));
    assert_eq!(passive.epsv_reply, Some(500));
    assert_eq!(
        passive.pasv_advertised,
        Some(std::net::Ipv4Addr::new(127, 0, 0, 2))
    );
    assert!(passive.advertised_differs_from_peer);
    assert_eq!(
        passive.data_address.map(|address| address.ip()),
        Some(fixture.server.addr.ip())
    );
    assert_eq!(run.entries.len(), 2);
}

#[tokio::test]
async fn epsv_only_refuses_instead_of_using_pasv() {
    let fixture = setup(
        Script {
            epsv: false,
            ..Script::default()
        },
        Config {
            passive: PassivePolicy::EpsvOnly,
            ..Config::default()
        },
    )
    .await;
    let run = list(&fixture, 1).await;
    assert_eq!(
        run.terminal.failure(),
        Some(BrowserErrorCode::UnsupportedPath)
    );
    assert!(!fixture.server.commands().iter().any(|line| line == "PASV"));
}

#[tokio::test]
async fn a_fin_without_close_notify_is_never_completion() {
    let fixture = setup(
        Script {
            data_end: DataEndMode::FinWithoutCloseNotify,
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let run = list(&fixture, 1).await;
    assert_eq!(run.terminal.failure(), Some(BrowserErrorCode::Protocol));
    assert_eq!(
        run.facts.failure.unwrap().detail,
        FtpDetail::DataEnd(DataEndKind::UnauthenticatedEof)
    );
    // The control channel did report 226; it is still not completion.
    assert_eq!(run.facts.transfer.completion, Some(226));
    assert!(run.settlement.facts.enumeration.is_none());
    // The window whose end failed publishes nothing.
    assert_eq!(run.entries.len(), 0);
    assert_released(&fixture, &run).await;
}

#[tokio::test]
async fn b06_a_failure_reply_after_a_clean_data_end_is_never_completion() {
    for completion in [
        &b"451 Requested action aborted: local error\r\n"[..],
        &b"426 Connection closed; transfer aborted\r\n"[..],
        &b"225 Data connection open; no transfer in progress\r\n"[..],
    ] {
        let fixture = setup(
            Script {
                completion: completion.to_vec(),
                ..Script::default()
            },
            Config::default(),
        )
        .await;
        let run = list(&fixture, 1).await;
        assert_eq!(run.facts.transfer.data_end, Some(DataEnd::TlsCloseNotify));
        assert!(
            matches!(run.terminal, Terminal::Failed(_)),
            "{completion:?} became completion"
        );
        assert!(run.settlement.facts.enumeration.is_none());
        assert_released(&fixture, &run).await;
    }
}

#[tokio::test]
async fn a_missing_completion_reply_is_not_completion() {
    let fixture = setup(
        Script {
            completion: Vec::new(),
            ..Script::default()
        },
        Config {
            limits: FtpProtocolLimits {
                reply_timeout: Duration::from_millis(300),
                ..FtpProtocolLimits::prototype()
            },
            ..Config::default()
        },
    )
    .await;
    let run = list(&fixture, 1).await;
    assert_eq!(
        run.terminal.failure(),
        Some(BrowserErrorCode::EndpointUnavailable)
    );
    assert_eq!(run.facts.cleanup.control_phase, Some(ControlPhase::Unknown));
    assert!(run.facts.cleanup.retired_without_quit);
    assert_released(&fixture, &run).await;
}

#[tokio::test]
async fn b21_a_visible_truncation_notice_is_known_truncated() {
    let fixture = setup(
        Script {
            completion: b"226-Output truncated to 2000 matches\r\n226 2000 matches total\r\n"
                .to_vec(),
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let run = list(&fixture, 1).await;
    let Terminal::End(end) = &run.terminal else {
        panic!("not an end")
    };
    assert_eq!(end.basis, CompletenessBasis::KnownTruncated);
    assert!(end.omissions.known_truncated);
    assert_eq!(
        end.completed_basis(),
        Some(CompletenessBasis::KnownTruncated)
    );
    let legal = run.facts.legal_end.unwrap();
    assert_eq!(
        (legal.truncation_limit, legal.reported_total),
        (Some(2000), Some(2000))
    );
}

#[tokio::test]
async fn b21_silent_server_skips_stay_server_reported_and_client_skips_degrade() {
    // A server that silently omits entries ends like a complete one.
    let fixture_silent = setup(Script::default(), Config::default()).await;
    let run = list(&fixture_silent, 1).await;
    let Terminal::End(end) = &run.terminal else {
        panic!("not an end")
    };
    assert_eq!(
        end.completed_basis(),
        Some(CompletenessBasis::ServerReported)
    );
    assert_eq!(end.omissions.server_skipped, None);
    // Lines the client cannot represent are counted and degrade the end.
    let mut listing = b"type=file;size=1; ok\r\ntype=file; bare-lf\n".to_vec();
    listing.extend_from_slice(b"type=file; ");
    listing.extend(std::iter::repeat_n(b'x', 20_000));
    listing.extend_from_slice(b"\r\ntype=file;size=2; \xff\xferaw\r\ntype=file; a/b\r\n");
    let fixture = setup(
        Script {
            listing,
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let run = list(&fixture, 1).await;
    let Terminal::End(end) = &run.terminal else {
        panic!("not an end")
    };
    assert_eq!(end.basis, CompletenessBasis::ServerReported);
    assert_eq!(end.omissions.client_skipped, 2);
    assert_eq!(end.omissions.unrepresentable, 1);
    assert_eq!(
        end.completed_basis(),
        Some(CompletenessBasis::KnownTruncated)
    );
    assert_eq!(names(&run.entries), vec![&b"ok"[..], &b"\xff\xferaw"[..]]);
}

#[tokio::test]
async fn batches_follow_demand_and_carry_window_evidence() {
    let fixture = setup(
        Script {
            listing: large_listing(5_000),
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let epoch = fixture.driver.capability_epoch();
    let run = drive(
        &fixture,
        preparation(1, b"/big", epoch, slice_limits()),
        700,
        None,
    )
    .await;
    let Terminal::End(end) = &run.terminal else {
        panic!("{:?}", run.facts.failure)
    };
    assert_eq!(run.entries.len(), 5_000);
    assert_eq!(run.batches, 5_000usize.div_ceil(700));
    assert!(end.interval.start <= end.interval.end);
    assert!(run.facts.max_batch_retained > 0);
    // One authentication plus one ticket per published window; every
    // ticket was consumed exactly once.
    let state = fixture.authority.state();
    assert_eq!(state.actions[0], AccessAction::Authenticate);
    assert!(
        state.actions[1..]
            .iter()
            .all(|action| *action == AccessAction::Enumerate)
    );
    assert_eq!(state.outcomes.len(), state.actions.len());
    let windows: Vec<&RequestOutcome> = state.outcomes[1..].iter().collect();
    assert_eq!(windows[0].cost.logical_requests, 1);
    assert!(
        windows[1..].iter().all(
            |outcome| outcome.cost.logical_requests == 0 && outcome.cost.physical_attempts == 0
        )
    );
}

#[tokio::test]
async fn cancel_closes_data_then_abor_then_noop_and_never_reuses_the_connection() {
    let fixture = setup(
        Script {
            listing: large_listing(200_000),
            slow: true,
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let epoch = fixture.driver.capability_epoch();
    let request = preparation(1, b"/big", epoch, slice_limits());
    let stop = fixture.driver.new_stop_handle(request.id);
    let prepared = fixture.driver.prepare(request, stop.clone()).await.unwrap();
    let mut operation = fixture
        .driver
        .begin(
            prepared.into_operation().unwrap(),
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop.clone(),
            fixture.authority.clone(),
        )
        .unwrap();
    let diagnostics = operation.diagnostics();
    assert!(matches!(
        operation.next(demand(1024)).await,
        DriverStep::Batch(_)
    ));
    stop.request_stop(StopReason::Cancelled);
    assert!(matches!(
        operation.next(demand(1024)).await,
        DriverStep::Stopped
    ));
    // Before finish sends anything, the server already sees its data
    // connection fail: the Driver closed it first.
    assert!(fixture.server.wait_for("<data write failed>").await);
    assert!(!fixture.server.commands().iter().any(|line| line == "ABOR"));
    let settlement = operation
        .finish(FinishReason::Stopped(StopReason::Cancelled))
        .await
        .settlement;
    let run = Run {
        entries: Vec::new(),
        batches: 1,
        terminal: Terminal::Stopped,
        settlement,
        facts: diagnostics.lock().unwrap().clone(),
    };
    assert!(run.settlement.facts.enumeration.is_none());
    let cleanup = &run.facts.cleanup;
    assert_eq!(cleanup.control_phase, Some(ControlPhase::TransferOpen));
    assert_eq!(cleanup.abort.abort_replies, vec![426, 226]);
    assert_eq!(cleanup.abort.sentinel_replies, vec![200]);
    assert!(cleanup.abort.synced);
    let log = fixture.server.commands();
    let data_failed = log
        .iter()
        .position(|line| line == "<data write failed>")
        .unwrap();
    let abor = log.iter().position(|line| line == "ABOR").unwrap();
    assert!(data_failed < abor);
    let commands: Vec<&String> = log[abor..]
        .iter()
        .filter(|line| !line.starts_with('<'))
        .collect();
    assert_eq!(commands, ["ABOR", "NOOP", "QUIT"]);
    assert_eq!(
        fixture.authority.state().cleanup_actions,
        vec![
            CleanupAction::AbortOwnedTransfer,
            CleanupAction::ConsumeFinalControlReply,
            CleanupAction::CloseOwnedChannel,
        ]
    );
    assert_eq!(run.settlement.facts.cost.cleanup_calls, 3);
    assert_released(&fixture, &run).await;
    // Retired, not pooled: the next operation opens its own connection.
    let before = fixture.server.connections.load(AtomicOrdering::SeqCst);
    let epoch = fixture.driver.capability_epoch();
    let again = drive(
        &fixture,
        preparation(2, b"/big", epoch, slice_limits()),
        1024,
        Some(1),
    )
    .await;
    assert!(matches!(again.terminal, Terminal::Stopped));
    assert_eq!(
        fixture.server.connections.load(AtomicOrdering::SeqCst),
        before + 1
    );
}

/// ProFTPD 1.3.9c answered ABOR with 226 before the transfer's 426;
/// vsftpd 3.0.5 sent 426 then 225; Pure-FTPd 1.0.54 the transfer's 226,
/// then the ABOR's (all 5/5 in the WP11a-0 container runs).
#[tokio::test]
async fn the_sentinel_settles_every_observed_abort_order() {
    for (replies, expected_abort, expected_sentinel) in [
        (
            &b"226 Abort successful\r\n426 Transfer aborted. Data connection closed\r\n"[..],
            vec![226],
            vec![426, 200],
        ),
        (
            &b"426 Failure writing network stream.\r\n225 No transfer to ABOR.\r\n"[..],
            vec![426, 225],
            vec![200],
        ),
        (
            &b"226 1000002 matches total\r\n226 Since you see this ABOR must've succeeded\r\n"[..],
            vec![226],
            vec![226, 200],
        ),
    ] {
        let fixture = setup(
            Script {
                listing: large_listing(200_000),
                slow: true,
                abort_replies: replies,
                ..Script::default()
            },
            Config::default(),
        )
        .await;
        let epoch = fixture.driver.capability_epoch();
        let run = drive(
            &fixture,
            preparation(1, b"/big", epoch, slice_limits()),
            1024,
            Some(1),
        )
        .await;
        let abort = &run.facts.cleanup.abort;
        assert_eq!(abort.abort_replies, expected_abort);
        assert_eq!(abort.sentinel_replies, expected_sentinel);
        assert!(abort.synced);
        assert_eq!(run.facts.cleanup.quit_reply, Some(221));
        assert_released(&fixture, &run).await;
    }
}

#[tokio::test]
async fn an_unanswered_abor_retires_the_connection_within_the_cleanup_deadline() {
    let fixture = setup(
        Script {
            listing: large_listing(200_000),
            slow: true,
            abort_replies: b"",
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let epoch = fixture.driver.capability_epoch();
    let mut request = preparation(1, b"/big", epoch, slice_limits());
    request.limits.wall = Duration::from_secs(2);
    request.cleanup.grace = Duration::from_millis(300);
    let started = std::time::Instant::now();
    let stop = fixture.driver.new_stop_handle(request.id);
    let prepared = fixture.driver.prepare(request, stop.clone()).await.unwrap();
    let mut operation = fixture
        .driver
        .begin(
            prepared.into_operation().unwrap(),
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop.clone(),
            fixture.authority.clone(),
        )
        .unwrap();
    let diagnostics = operation.diagnostics();
    assert!(matches!(
        operation.next(demand(1024)).await,
        DriverStep::Batch(_)
    ));
    stop.request_stop(StopReason::Cancelled);
    assert!(matches!(
        operation.next(demand(1024)).await,
        DriverStep::Stopped
    ));
    let settlement = operation
        .finish(FinishReason::Stopped(StopReason::Cancelled))
        .await
        .settlement;
    assert!(started.elapsed() < Duration::from_secs(5));
    let facts = diagnostics.lock().unwrap().clone();
    assert!(facts.cleanup.abort.abort_sent);
    assert!(!facts.cleanup.abort.synced);
    assert!(facts.cleanup.retired_without_quit);
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
    assert!(!fixture.server.commands().iter().any(|line| line == "QUIT"));
}

#[tokio::test]
async fn refused_cleanup_admission_retires_without_protocol() {
    let fixture = setup(
        Script {
            listing: large_listing(200_000),
            slow: true,
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    fixture.authority.state().refuse_cleanup = true;
    let epoch = fixture.driver.capability_epoch();
    let run = drive(
        &fixture,
        preparation(1, b"/big", epoch, slice_limits()),
        1024,
        Some(1),
    )
    .await;
    assert!(matches!(run.terminal, Terminal::Stopped));
    assert!(!run.facts.cleanup.abort.abort_sent);
    assert!(run.facts.cleanup.retired_without_quit);
    assert!(!fixture.server.commands().iter().any(|line| line == "ABOR"));
    assert_released(&fixture, &run).await;
}

#[tokio::test]
async fn slice_entry_and_byte_limits_stop_and_settle_the_transfer() {
    let fixture = setup(
        Script {
            listing: large_listing(50_000),
            slow: true,
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let epoch = fixture.driver.capability_epoch();
    let mut limits = slice_limits();
    limits.entries = 3_000;
    let run = drive(&fixture, preparation(1, b"/big", epoch, limits), 1024, None).await;
    // Two full windows, then the window that met the limit publishes the
    // entries it read within it; only then does the operation fail.
    assert_eq!(run.batches, 3);
    assert_eq!(names(&run.entries), listing_prefix(3_000));
    assert_eq!(run.terminal.failure(), Some(BrowserErrorCode::Limit));
    let Terminal::Failed(failure) = &run.terminal else {
        unreachable!()
    };
    assert_eq!(failure.limiting_axis, Some(BrowserLimitReason::Entries));
    // A failed operation never claims an End.
    assert!(run.settlement.facts.enumeration.is_none());
    assert!(run.facts.cleanup.abort.abort_sent);
    assert_released(&fixture, &run).await;

    let fixture = setup(
        Script {
            listing: large_listing(50_000),
            slow: true,
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let mut limits = slice_limits();
    limits.source_bytes = 64 * 1024;
    let epoch = fixture.driver.capability_epoch();
    let run = drive(&fixture, preparation(1, b"/big", epoch, limits), 1024, None).await;
    let Terminal::Failed(failure) = &run.terminal else {
        panic!("not limited")
    };
    assert_eq!(failure.limiting_axis, Some(BrowserLimitReason::Bytes));
    assert!(run.settlement.facts.cost.source_bytes <= 64 * 1024);
    // Every complete line read within the byte limit is published, in
    // order; the cut line after them is not.
    assert!(!run.entries.is_empty());
    assert_eq!(run.entries.len() as u64, run.facts.counters.entries);
    assert_eq!(names(&run.entries), listing_prefix(run.entries.len()));
    assert!(run.settlement.facts.enumeration.is_none());
    assert_released(&fixture, &run).await;
}

#[tokio::test]
async fn reads_never_overrun_the_window_quote_or_the_slice_bytes() {
    // The whole listing arrives at once, so one unbounded read would take
    // far more than either quote.
    let fixture = setup(
        Script {
            listing: large_listing(50_000),
            ..Script::default()
        },
        Config {
            limits: FtpProtocolLimits {
                window_bytes: 4_096,
                ..FtpProtocolLimits::prototype()
            },
            ..Config::default()
        },
    )
    .await;
    let epoch = fixture.driver.capability_epoch();
    let mut limits = slice_limits();
    limits.source_bytes = 10_000;
    let run = drive(&fixture, preparation(1, b"/big", epoch, limits), 1024, None).await;
    let Terminal::Failed(failure) = &run.terminal else {
        panic!("not limited")
    };
    assert_eq!(failure.limiting_axis, Some(BrowserLimitReason::Bytes));
    assert!(run.settlement.facts.cost.source_bytes <= 10_000);
    assert!(run.facts.transfer.data_bytes <= 10_000);
    let state = fixture.authority.state();
    // One MLSD request owns all windows, including TLS framing/handshake.
    assert_eq!(state.outcomes.len(), 2);
    assert!(state.outcomes[1].cost.source_bytes <= 10_000);
    // Discarded read-ahead is charged once, not per window.
    assert!(run.settlement.facts.cost.read_ahead <= 4_096);
}

fn enumerations(fixture: &Fixture) -> usize {
    fixture
        .authority
        .state()
        .actions
        .iter()
        .filter(|action| **action == AccessAction::Enumerate)
        .count()
}

async fn begin_listing(fixture: &Fixture, limits: SliceLimits) -> (FtpOperation, FtpStop) {
    let epoch = fixture.driver.capability_epoch();
    let request = preparation(1, b"/big", epoch, limits);
    let stop = fixture.driver.new_stop_handle(request.id);
    let prepared = fixture.driver.prepare(request, stop.clone()).await.unwrap();
    let operation = fixture
        .driver
        .begin(
            prepared.into_operation().unwrap(),
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop.clone(),
            fixture.authority.clone(),
        )
        .unwrap();
    (operation, stop)
}

#[tokio::test]
async fn a_stop_publishes_nothing_already_buffered_and_mints_no_ticket() {
    // A fast server writes all 5,000 lines at once: after the first small
    // batch, thousands of complete lines already sit in the buffer.
    let fixture = setup(
        Script {
            listing: large_listing(5_000),
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let (mut operation, stop) = begin_listing(&fixture, slice_limits()).await;
    let DriverStep::Batch(first) = operation.next(demand(10)).await else {
        panic!("no first batch")
    };
    assert_eq!(first.entries.len(), 10);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let tickets = enumerations(&fixture);
    stop.request_stop(StopReason::Cancelled);
    for _ in 0..3 {
        assert!(matches!(
            operation.next(demand(10)).await,
            DriverStep::Stopped
        ));
    }
    assert_eq!(enumerations(&fixture), tickets);
    let settlement = operation
        .finish(FinishReason::Stopped(StopReason::Cancelled))
        .await
        .settlement;
    assert_eq!(
        settlement.facts.resources,
        ResourceSettlement::TransferredToObservation
    );
    assert!(
        settlement
            .remaining
            .as_ref()
            .unwrap()
            .live_resources()
            .bytes
            > 0
    );
    drop(first);
    assert_eq!(
        settlement.remaining.as_ref().unwrap().live_resources(),
        LiveResources::default()
    );
    assert!(settlement.facts.enumeration.is_none());
}

#[tokio::test]
async fn an_expired_slice_publishes_nothing_already_buffered_and_mints_no_ticket() {
    let fixture = setup(
        Script {
            listing: large_listing(5_000),
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let mut limits = slice_limits();
    limits.wall = Duration::from_millis(600);
    let (mut operation, _stop) = begin_listing(&fixture, limits).await;
    assert!(matches!(
        operation.next(demand(10)).await,
        DriverStep::Batch(_)
    ));
    tokio::time::sleep(Duration::from_millis(900)).await;
    let tickets = enumerations(&fixture);
    for _ in 0..3 {
        let DriverStep::Failed(failure) = operation.next(demand(10)).await else {
            panic!("a batch followed the Slice wall")
        };
        assert_eq!(failure.code, BrowserErrorCode::OperationExpired);
        assert_eq!(failure.limiting_axis, Some(BrowserLimitReason::Deadline));
    }
    assert_eq!(enumerations(&fixture), tickets);
    let settlement = operation
        .finish(FinishReason::Failed(BrowserFailure {
            qualification_reason: None,
            omissions: Default::default(),
            code: BrowserErrorCode::OperationExpired,
            limiting_axis: Some(BrowserLimitReason::Deadline),
        }))
        .await
        .settlement;
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
}

#[tokio::test]
async fn an_unusable_demand_is_refused_before_any_sign_in() {
    let fixture = setup(Script::default(), Config::default()).await;
    let (mut operation, _stop) = begin_listing(&fixture, slice_limits()).await;
    for demand in [
        demand(0),
        BatchDemand {
            retained_bytes: 0,
            ..demand(10)
        },
    ] {
        let DriverStep::Failed(failure) = operation.next(demand).await else {
            panic!("an unusable demand was served")
        };
        assert_eq!(failure.code, BrowserErrorCode::Limit);
        assert_eq!(
            failure.limiting_axis,
            Some(BrowserLimitReason::ResidentCapacity)
        );
    }
    let settlement = operation.finish(FinishReason::End).await.settlement;
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
    assert_eq!(fixture.server.connections.load(AtomicOrdering::SeqCst), 0);
    assert!(fixture.authority.state().actions.is_empty());
}

fn loopback_resolver(_: &str, port: u16) -> std::io::Result<Vec<std::net::SocketAddr>> {
    Ok(vec![std::net::SocketAddr::from(([127, 0, 0, 1], port))])
}

fn slow_resolver(host: &str, port: u16) -> std::io::Result<Vec<std::net::SocketAddr>> {
    std::thread::sleep(Duration::from_millis(1_500));
    loopback_resolver(host, port)
}

fn named_fixture(server: FakeServer, resolve: ResolveFn) -> Fixture {
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let mut endpoint =
        FtpsEndpoint::new("ftps.resolver.test", server.addr.port(), FtpsMode::Explicit).unwrap();
    endpoint.tls_name = ServerName::try_from("localhost").unwrap().to_owned();
    let driver = FtpDriver::new(
        FtpDriverConfig {
            mlst_root_probe: false,
            endpoint,
            reporter: None,
            trust: FtpsTrust::Roots(vec![server.pki.ca.clone()]),
            binding: binding(),
            capability_epoch: CapabilityEpoch(1),
            limits: FtpProtocolLimits::prototype(),
            passive: PassivePolicy::EpsvThenPasv,
            max_operations: 2,
            tls: TlsProfile::default(),
        },
        StaticCredentials::new(PASSWORD),
        Arc::clone(&clock),
    )
    .unwrap()
    .with_resolver(resolve);
    let authority = TestAuthority::new(Arc::clone(&clock));
    Fixture {
        max_operations: 2,
        server,
        driver,
        authority,
        clock,
    }
}

#[tokio::test]
async fn a_host_name_resolves_on_an_owned_task_before_connecting() {
    let server = fake_server::start(Script::default()).await;
    let fixture = named_fixture(server, loopback_resolver);
    let run = list(&fixture, 1).await;
    assert!(
        matches!(run.terminal, Terminal::End(_)),
        "{:?}",
        run.facts.failure
    );
    assert!(!run.facts.cleanup.resolver_quarantined);
    assert_released(&fixture, &run).await;
}

/// Starts a listing whose host-name resolution outlives a stop and settles
/// it while the resolver still runs.
async fn settle_during_resolution(
    fixture: &Fixture,
) -> (Settlement, Arc<Mutex<FtpOperationFacts>>) {
    let epoch = fixture.driver.capability_epoch();
    let mut request = preparation(1, b"/dir", epoch, slice_limits());
    request.limits.wall = Duration::from_millis(300);
    request.cleanup.grace = Duration::from_millis(100);
    let stop = fixture.driver.new_stop_handle(request.id);
    let prepared = fixture.driver.prepare(request, stop.clone()).await.unwrap();
    let mut operation = fixture
        .driver
        .begin(
            prepared.into_operation().unwrap(),
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop.clone(),
            fixture.authority.clone(),
        )
        .unwrap();
    let diagnostics = operation.diagnostics();
    let stopper = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        stop.request_stop(StopReason::Cancelled);
    };
    let (step, ()) = tokio::join!(operation.next(demand(10)), stopper);
    assert!(matches!(step, DriverStep::Stopped));
    let settlement = operation
        .finish(FinishReason::Stopped(StopReason::Cancelled))
        .await
        .settlement;
    let settlement = fixture.authority.settle_operation(
        settlement.operation,
        settlement.facts,
        settlement.remaining,
    );
    (settlement, diagnostics)
}

/// The quarantine rule: an owner may be released only once its live
/// resources are zero, and nobody drops it before, so it must get there by
/// itself. Waits up to three seconds for `live` to read `target`.
async fn reaches(owner: &dyn RetainedOwnership, target: LiveResources) -> bool {
    for _ in 0..300 {
        if owner.live_resources() == target {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    false
}

#[tokio::test]
async fn an_unfinished_resolution_releases_its_quarantined_permit_as_it_exits() {
    let server = fake_server::start(Script::default()).await;
    let fixture = named_fixture(server, slow_resolver);
    let (settlement, diagnostics) = settle_during_resolution(&fixture).await;
    assert_eq!(settlement.facts.resources, ResourceSettlement::Quarantined);
    assert_eq!(
        settlement.facts.live,
        LiveResources {
            tasks: 1,
            permits: 1,
            ..LiveResources::default()
        }
    );
    assert!(diagnostics.lock().unwrap().cleanup.resolver_quarantined);
    let remaining = settlement.remaining.expect("quarantined owner");
    // The permit stays paid while the resolver runs.
    assert_eq!(fixture.driver.shared.permits.available_permits(), 1);
    assert!(
        reaches(&*remaining, LiveResources::default()).await,
        "the quarantine never reached zero: {:?}",
        remaining.live_resources()
    );
    // The permit came back by itself, before anyone released the owner.
    assert_eq!(fixture.driver.shared.permits.available_permits(), 2);
    drop(remaining);
    assert_eq!(fixture.driver.shared.permits.available_permits(), 2);
    assert_eq!(fixture.server.connections.load(AtomicOrdering::SeqCst), 0);
}

#[tokio::test]
async fn a_quarantine_joins_the_authoritys_own_remaining_owner() {
    let server = fake_server::start(Script::default()).await;
    let fixture = named_fixture(server, slow_resolver);
    let kept = LiveResources {
        bytes: 7,
        ..LiveResources::default()
    };
    let dropped = Arc::new(AtomicBool::new(false));
    fixture.authority.state().retain_on_settle = Some(AuthorityRetained {
        live: kept,
        dropped: Arc::clone(&dropped),
    });
    let (settlement, _) = settle_during_resolution(&fixture).await;
    assert_eq!(settlement.facts.resources, ResourceSettlement::Quarantined);
    let remaining = settlement.remaining.expect("merged owner");
    // Neither owner replaced the other: their live resources add up.
    assert_eq!(
        remaining.live_resources(),
        LiveResources {
            bytes: 7,
            tasks: 1,
            permits: 1,
            ..LiveResources::default()
        }
    );
    assert!(!dropped.load(AtomicOrdering::SeqCst));
    // The quarantine's part reaches zero by itself; the authority's stays.
    assert!(
        reaches(&*remaining, kept).await,
        "{:?}",
        remaining.live_resources()
    );
    assert_eq!(fixture.driver.shared.permits.available_permits(), 2);
    assert!(!dropped.load(AtomicOrdering::SeqCst));
    drop(remaining);
    assert!(dropped.load(AtomicOrdering::SeqCst));
}

#[tokio::test]
async fn cleanup_spends_no_more_calls_or_bytes_than_its_allowance() {
    for (calls, bytes) in [(1, 64 * 1024), (8, 10)] {
        let fixture = setup(
            Script {
                listing: large_listing(200_000),
                slow: true,
                ..Script::default()
            },
            Config::default(),
        )
        .await;
        let epoch = fixture.driver.capability_epoch();
        let mut request = preparation(1, b"/big", epoch, slice_limits());
        request.cleanup.calls = calls;
        request.cleanup.bytes = bytes;
        let run = drive(&fixture, request, 1024, Some(1)).await;
        assert!(matches!(run.terminal, Terminal::Stopped));
        let cost = run.settlement.facts.cost;
        assert!(cost.cleanup_calls <= calls, "{cost:?}");
        assert!(cost.cleanup_bytes <= bytes, "{cost:?}");
        assert_eq!(run.facts.cleanup.abort.abort_sent, bytes >= 64 * 1024);
        assert!(!run.facts.cleanup.abort.synced);
        assert!(run.facts.cleanup.retired_without_quit);
        let log = fixture.server.commands();
        assert!(!log.iter().any(|line| line == "QUIT"));
        if calls == 1 {
            assert!(!log.iter().any(|line| line == "NOOP"));
        }
        assert_released(&fixture, &run).await;
    }
}

#[tokio::test]
async fn the_slice_wall_is_operation_expired() {
    let fixture = setup(
        Script {
            listing: large_listing(200_000),
            slow: true,
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let epoch = fixture.driver.capability_epoch();
    let mut limits = slice_limits();
    limits.wall = Duration::from_millis(800);
    let run = drive(&fixture, preparation(1, b"/big", epoch, limits), 1024, None).await;
    let Terminal::Failed(failure) = &run.terminal else {
        panic!("not expired")
    };
    assert_eq!(failure.code, BrowserErrorCode::OperationExpired);
    assert_eq!(failure.limiting_axis, Some(BrowserLimitReason::Deadline));
    assert_released(&fixture, &run).await;
}

#[tokio::test]
async fn a_paused_stream_beyond_its_backpressure_budget_ends() {
    let fixture = setup(
        Script {
            listing: large_listing(20_000),
            slow: true,
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let epoch = fixture.driver.capability_epoch();
    let request = preparation(1, b"/big", epoch, slice_limits());
    let stop = fixture.driver.new_stop_handle(request.id);
    let prepared = fixture.driver.prepare(request, stop.clone()).await.unwrap();
    let mut operation = fixture
        .driver
        .begin(
            prepared.into_operation().unwrap(),
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            fixture.authority.clone(),
        )
        .unwrap();
    let budgeted = |_clock: &Arc<dyn BrowserClock>| BatchDemand {
        entries: 512,
        retained_bytes: 1 << 20,
        backpressure_budget: Duration::from_millis(100),
    };
    assert!(matches!(
        operation.next(budgeted(&fixture.clock)).await,
        DriverStep::Batch(_)
    ));
    tokio::time::sleep(Duration::from_millis(300)).await;
    let DriverStep::Failed(failure) = operation.next(budgeted(&fixture.clock)).await else {
        panic!("a stalled stream continued")
    };
    assert_eq!(
        failure.limiting_axis,
        Some(BrowserLimitReason::Backpressure)
    );
    let settlement = operation
        .finish(FinishReason::Failed(failure))
        .await
        .settlement;
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
}

#[tokio::test]
async fn a_revoked_completion_publishes_no_further_batch() {
    let fixture = setup(
        Script {
            listing: large_listing(20_000),
            slow: true,
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    // Authentication and the first window complete; the second is refused.
    fixture.authority.state().refuse_completions_after = Some(2);
    let epoch = fixture.driver.capability_epoch();
    let run = drive(
        &fixture,
        preparation(1, b"/big", epoch, slice_limits()),
        1024,
        None,
    )
    .await;
    assert_eq!(run.batches, 1);
    assert_eq!(run.terminal.failure(), Some(BrowserErrorCode::Revoked));
    assert_released(&fixture, &run).await;
}

#[tokio::test]
async fn data_tls_before_150_does_not_deadlock() {
    let fixture = setup(
        Script {
            tls_before_preliminary: true,
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let run = list(&fixture, 1).await;
    assert!(matches!(run.terminal, Terminal::End(_)));
    assert!(run.facts.transfer.tls_before_preliminary);
}

#[tokio::test]
async fn a_reuse_requiring_server_refuses_a_full_data_handshake() {
    let fixture = setup(
        Script::default(),
        Config {
            tls: TlsProfile::for_test(false, false),
            ..Config::default()
        },
    )
    .await;
    let run = list(&fixture, 1).await;
    assert_eq!(
        run.facts.transfer.data_tls.and_then(|tls| tls.handshake),
        Some(HandshakeKind::Full)
    );
    assert_eq!(run.terminal.failure(), Some(BrowserErrorCode::Protocol));
    assert_eq!(run.facts.transfer.completion, Some(522));
}

#[tokio::test]
async fn tls12_data_connections_resume_the_control_session() {
    let fixture = setup(
        Script::default(),
        Config {
            tls: TlsProfile::for_test(true, true),
            ..Config::default()
        },
    )
    .await;
    let run = list(&fixture, 1).await;
    assert!(
        matches!(run.terminal, Terminal::End(_)),
        "{:?}",
        run.facts.failure
    );
    let data = run.facts.transfer.data_tls.unwrap();
    assert_eq!(data.version, Some(rustls::ProtocolVersion::TLSv1_2));
    assert_eq!(data.handshake, Some(HandshakeKind::Resumed));
}

#[tokio::test]
async fn a_server_without_mlsd_is_not_qualified_with_a_stated_reason() {
    let fixture = setup(
        Script {
            feat_reply: b"211-Features:\r\n EPSV\r\n PASV\r\n SIZE\r\n MDTM\r\n211 End\r\n"
                .to_vec(),
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let directory = directory_binding(b"/dir");
    let before = fixture.driver.source_traits(&directory).unwrap();
    assert_eq!(
        before.enumeration.qualification.server,
        BrowserQualificationState::Unknown
    );
    let run = list(&fixture, 1).await;
    assert_eq!(
        run.terminal.failure(),
        Some(BrowserErrorCode::UnsupportedPath)
    );
    assert_eq!(
        run.facts.failure.unwrap().detail,
        FtpDetail::MachineListingNotAdvertised
    );
    // No LIST, no data connection: the failure is not an empty directory.
    let log = fixture.server.commands();
    assert!(
        !log.iter()
            .any(|line| line.starts_with("LIST") || line == "EPSV")
    );
    assert_eq!(run.entries.len(), 0);
    let finding = fixture.driver.qualification_finding().unwrap();
    assert_eq!(finding, FtpQualificationFinding::MachineListingUnavailable);
    let after = fixture.driver.source_traits(&directory).unwrap();
    assert_eq!(
        after.epoch, before.epoch,
        "Driver reports a finding; the core mints the next epoch"
    );
    assert_eq!(
        after.enumeration.qualification.reason,
        Some(crate::workspace_browser::wire::BrowserQualificationReason::MachineListingUnavailable)
    );
    assert_eq!(
        after.enumeration.qualification.server,
        BrowserQualificationState::Unsupported
    );
    assert_eq!(
        after.enumeration.qualification.application,
        BrowserQualificationState::NotQualified
    );
    // A stale-epoch or ordinary new pass is refused without network work.
    let connections = fixture.server.connections.load(AtomicOrdering::SeqCst);
    for (epoch, code) in [
        (CapabilityEpoch(0), BrowserErrorCode::ContinuationInvalid),
        (after.epoch, BrowserErrorCode::UnsupportedPath),
    ] {
        let request = preparation(2, b"/dir", epoch, slice_limits());
        let error = fixture
            .driver
            .prepare(request, fixture.driver.new_stop_handle(OperationId(2)))
            .await
            .err()
            .unwrap();
        assert_eq!(error.failure.code, code);
        assert!(error.retained.is_none());
    }
    assert_eq!(
        fixture.server.connections.load(AtomicOrdering::SeqCst),
        connections
    );
    // Budgeted requalification may still try, and finds the same server.
    let mut request = preparation(3, b"/dir", after.epoch, slice_limits());
    request.purpose = OperationPurpose::RequalifyLimitedScope;
    let run = drive(&fixture, request, 1024, None).await;
    assert_eq!(
        run.terminal.failure(),
        Some(BrowserErrorCode::UnsupportedPath)
    );
    assert_eq!(fixture.driver.capability_epoch(), after.epoch);
}

#[tokio::test]
async fn mlsd_not_implemented_without_feat_is_not_qualified() {
    let fixture = setup(
        Script {
            feat_reply: b"502 FEAT not implemented\r\n".to_vec(),
            mlsd_refusal: Some(b"500 Unknown command\r\n"),
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let run = list(&fixture, 1).await;
    assert_eq!(
        run.terminal.failure(),
        Some(BrowserErrorCode::UnsupportedPath)
    );
    assert_eq!(
        fixture.driver.qualification_finding(),
        Some(FtpQualificationFinding::MachineListingUnavailable)
    );
    assert_eq!(run.facts.cleanup.quit_reply, Some(221));
}

#[tokio::test]
async fn an_mlsd_550_stays_ambiguous_and_is_no_finding() {
    let fixture = setup(
        Script {
            mlsd_refusal: Some(b"550 No such file or directory\r\n"),
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let run = list(&fixture, 1).await;
    assert_eq!(run.terminal.failure(), Some(BrowserErrorCode::UnknownCause));
    assert_eq!(fixture.driver.qualification_finding(), None);
    assert_eq!(run.entries.len(), 0);
}

#[tokio::test]
async fn oversized_or_endless_replies_fail_as_protocol_errors() {
    let mut greeting = b"220 ".to_vec();
    greeting.extend(std::iter::repeat_n(b'a', 10_000));
    greeting.extend_from_slice(b"\r\n");
    let fixture = setup(
        Script {
            greeting,
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let run = list(&fixture, 1).await;
    assert_eq!(run.terminal.failure(), Some(BrowserErrorCode::Protocol));
    assert_eq!(
        run.facts.failure.unwrap().detail,
        FtpDetail::ReplyBound {
            step: FtpStep::Greeting,
            bound: ReplyBound::LineTooLong
        }
    );
    let mut feat = b"211-Features:\r\n".to_vec();
    for _ in 0..1_000 {
        feat.extend_from_slice(b" X\r\n");
    }
    let fixture = setup(
        Script {
            feat_reply: feat,
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let run = list(&fixture, 1).await;
    assert_eq!(run.terminal.failure(), Some(BrowserErrorCode::Protocol));
    assert_eq!(run.facts.cleanup.control_phase, Some(ControlPhase::Unknown));
}

#[tokio::test]
async fn admission_refuses_markers_probes_foreign_grants_and_unsafe_locators() {
    let fixture = setup(Script::default(), Config::default()).await;
    let epoch = fixture.driver.capability_epoch();
    // Locators that a control line cannot carry, or that are not canonical.
    for locator in [
        &b"dir"[..],
        b"/a\r\nDELE x",
        b"/a\0b",
        b"/a/../b",
        b"/a//b",
        b"/a/",
        b"/\xff",
    ] {
        let error = fixture
            .driver
            .prepare(
                preparation(1, locator, epoch, slice_limits()),
                fixture.driver.new_stop_handle(OperationId(1)),
            )
            .await
            .err()
            .unwrap();
        assert_eq!(
            error.failure.code,
            BrowserErrorCode::UnsupportedPath,
            "{locator:?}"
        );
    }
    let mut foreign = preparation(1, b"/dir", epoch, slice_limits());
    foreign.binding.as_mut().unwrap().revision = "revision-2".into();
    let mut anonymous = preparation(1, b"/dir", epoch, slice_limits());
    anonymous.acquisition = BrowserLeaseAcquisition::NoCredential;
    let mut probe = preparation(1, b"/dir", epoch, slice_limits());
    probe.purpose = OperationPurpose::Probe;
    let mut tiny = preparation(1, b"/dir", epoch, slice_limits());
    tiny.limits.logical_requests = 1;
    for (request, code) in [
        (foreign, BrowserErrorCode::ContinuationInvalid),
        (anonymous, BrowserErrorCode::UnsupportedPath),
        (probe, BrowserErrorCode::UnsupportedPath),
        (tiny, BrowserErrorCode::Limit),
    ] {
        let error = fixture
            .driver
            .prepare(request, fixture.driver.new_stop_handle(OperationId(1)))
            .await
            .err()
            .unwrap();
        assert_eq!(error.failure.code, code);
    }
    // begin: no caller marker or probe batch is admitted.
    let key = RawKey {
        name: RawName::new(b"a.txt".to_vec(), 64).unwrap(),
        comparator: BrowserComparator::NoGlobalOrder,
        facet: BrowserFacet::Name,
    };
    let probes = NameBindingProbeBatch::new(
        vec![NameBindingProbe {
            directory: directory_binding(b"/dir"),
            key: key.clone(),
            kind: ProbeKind::Ambiguous,
            expected_observation: ObservationGeneration(1),
        }],
        ProbeLimits {
            per_operation: CountAndBytes {
                count: 4,
                bytes: 4_096,
            },
        },
    )
    .unwrap();
    for work in [
        NamespaceWork::Enumerate(EnumerationStart::StartAfter(key)),
        NamespaceWork::Probes(probes),
    ] {
        let stop = fixture.driver.new_stop_handle(OperationId(4));
        let prepared = fixture
            .driver
            .prepare(preparation(4, b"/dir", epoch, slice_limits()), stop.clone())
            .await
            .unwrap();
        let error = fixture
            .driver
            .begin(
                prepared.into_operation().unwrap(),
                work,
                stop,
                fixture.authority.clone(),
            )
            .err()
            .unwrap();
        assert_eq!(error.failure.code, BrowserErrorCode::UnsupportedPath);
        // The idle permit came back synchronously with the refusal.
        assert!(error.retained.is_none());
        assert_eq!(fixture.driver.shared.permits.available_permits(), 2);
    }
    assert_eq!(fixture.server.connections.load(AtomicOrdering::SeqCst), 0);
}

#[tokio::test]
async fn credential_failures_are_classified_before_any_network_work() {
    let fixture = setup(Script::default(), Config::default()).await;
    let epoch = fixture.driver.capability_epoch();
    let unavailable = FtpDriver::new(
        FtpDriverConfig {
            mlst_root_probe: false,
            endpoint: FtpsEndpoint::new(
                "127.0.0.1",
                fixture.server.addr.port(),
                FtpsMode::Explicit,
            )
            .unwrap(),
            reporter: None,
            trust: FtpsTrust::Roots(vec![fixture.server.pki.ca.clone()]),
            binding: binding(),
            capability_epoch: epoch,
            limits: FtpProtocolLimits::prototype(),
            passive: PassivePolicy::EpsvThenPasv,
            max_operations: 1,
            tls: TlsProfile::default(),
        },
        StaticCredentials {
            available: false,
            ..StaticCredentials::new(PASSWORD)
        },
        Arc::clone(&fixture.clock),
    )
    .unwrap();
    let error = unavailable
        .prepare(
            preparation(1, b"/dir", epoch, slice_limits()),
            unavailable.new_stop_handle(OperationId(1)),
        )
        .await
        .err()
        .unwrap();
    assert_eq!(error.failure.code, BrowserErrorCode::CredentialUnavailable);
    assert_eq!(unavailable.shared.permits.available_permits(), 1);
    let injected = FtpDriver::new(
        FtpDriverConfig {
            mlst_root_probe: false,
            endpoint: FtpsEndpoint::new(
                "127.0.0.1",
                fixture.server.addr.port(),
                FtpsMode::Explicit,
            )
            .unwrap(),
            reporter: None,
            trust: FtpsTrust::Roots(vec![fixture.server.pki.ca.clone()]),
            binding: binding(),
            capability_epoch: epoch,
            limits: FtpProtocolLimits::prototype(),
            passive: PassivePolicy::EpsvThenPasv,
            max_operations: 1,
            tls: TlsProfile::default(),
        },
        StaticCredentials::new(b"secret\r\nDELE /x"),
        Arc::clone(&fixture.clock),
    )
    .unwrap();
    let error = injected
        .prepare(
            preparation(1, b"/dir", epoch, slice_limits()),
            injected.new_stop_handle(OperationId(1)),
        )
        .await
        .err()
        .unwrap();
    assert_eq!(error.failure.code, BrowserErrorCode::Unauthorized);
    assert_eq!(fixture.server.connections.load(AtomicOrdering::SeqCst), 0);
}

#[tokio::test]
async fn a_stopped_reservation_wait_holds_nothing() {
    let fixture = setup(
        Script::default(),
        Config {
            max_operations: 1,
            ..Config::default()
        },
    )
    .await;
    let epoch = fixture.driver.capability_epoch();
    let first = fixture
        .driver
        .prepare(
            preparation(1, b"/dir", epoch, slice_limits()),
            fixture.driver.new_stop_handle(OperationId(1)),
        )
        .await
        .unwrap();
    assert_eq!(first.reservations.live_resources().permits, 1);
    let stop = fixture.driver.new_stop_handle(OperationId(2));
    let trigger = stop.clone();
    let waiting = fixture
        .driver
        .prepare(preparation(2, b"/dir", epoch, slice_limits()), stop);
    let stopper = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        trigger.request_stop(StopReason::OwnerReleased);
    };
    let (result, ()) = tokio::join!(waiting, stopper);
    let error = result.err().unwrap();
    assert_eq!(error.failure.code, BrowserErrorCode::Cancelled);
    assert!(error.retained.is_none());
    drop(first);
    assert_eq!(fixture.driver.shared.permits.available_permits(), 1);
    // A finite reservation deadline is a capacity limit, not a hang.
    let held = fixture
        .driver
        .prepare(
            preparation(3, b"/dir", epoch, slice_limits()),
            fixture.driver.new_stop_handle(OperationId(3)),
        )
        .await
        .unwrap();
    let mut late = preparation(4, b"/dir", epoch, slice_limits());
    late.reservation_deadline = Tick(fixture.clock.now().0 + 50);
    let error = fixture
        .driver
        .prepare(late, fixture.driver.new_stop_handle(OperationId(4)))
        .await
        .err()
        .unwrap();
    assert_eq!(
        error.failure.limiting_axis,
        Some(BrowserLimitReason::ResourceCapacity)
    );
    drop(held);
}

#[tokio::test]
async fn passwords_never_reach_debug_output_failures_or_facts() {
    let fixture = setup(Script::default(), Config::default()).await;
    let run = list(&fixture, 1).await;
    assert!(
        fixture
            .server
            .commands()
            .contains(&"PASS <expected>".to_string())
    );
    let password = std::str::from_utf8(PASSWORD).unwrap();
    let credentials = FtpCredentials::new(b"spike".to_vec(), PASSWORD.to_vec());
    let rendered = [
        format!("{credentials:?}"),
        format!("{:?}", run.facts),
        format!("{:?}", run.settlement.facts),
        format!("{:?}", FtpsTrust::PinnedLeafSha256([1; 32])),
    ];
    assert_eq!(rendered[0], "FtpCredentials(<redacted>)");
    for text in &rendered {
        assert!(!text.contains(password), "{text}");
    }
    // A refused password: it was sent, and failures still carry only
    // codes and steps.
    let failing = setup(
        Script {
            pass_reply: b"530 Login incorrect.\r\n",
            ..Script::default()
        },
        Config::default(),
    )
    .await;
    let run = list(&failing, 1).await;
    assert!(
        failing
            .server
            .commands()
            .contains(&"PASS <expected>".to_string())
    );
    assert!(run.facts.establish.password_sent);
    assert_eq!(run.terminal.failure(), Some(BrowserErrorCode::Unauthorized));
    assert_eq!(
        run.facts.failure.unwrap().detail,
        FtpDetail::Reply {
            step: FtpStep::Pass,
            code: 530
        }
    );
    for text in [
        format!("{:?}", run.facts),
        format!("{:?}", run.settlement.facts),
        format!("{:?}", run.terminal.failure()),
    ] {
        assert!(!text.contains(password), "{text}");
    }
}

#[tokio::test]
async fn source_traits_state_a_non_resumable_unqualified_ftps_stream() {
    let fixture = setup(Script::default(), Config::default()).await;
    let traits = fixture
        .driver
        .source_traits(&directory_binding(b"/"))
        .unwrap();
    assert_eq!(traits.endpoint, EndpointKind::Ftps);
    assert_eq!(traits.binding, Some(binding()));
    assert_eq!(
        traits.enumeration.value,
        Some(EnumerationMode::NonResumableStream)
    );
    assert_eq!(
        traits.comparator.value,
        Some(BrowserComparator::NoGlobalOrder)
    );
    assert_eq!(
        traits.continuation.value,
        Some(CrossOperationContinuation::RestartOnly)
    );
    assert_eq!(traits.positioning.value, Some(Positioning::ForwardOnly));
    assert_eq!(
        traits.completion.value,
        Some(CompletionSignal::AuthenticatedTlsCloseAndControlCompletion)
    );
    assert_eq!(traits.identity.value, Some(CrossOperationIdentity::None));
    assert_eq!(traits.probe.value, Some(ProbeSupport::None));
    assert_eq!(traits.completion_rule, FTPS_COMPLETION_RULE);
    assert_eq!(
        traits
            .completion_rule
            .attempt_deadline(Tick(50), Tick(40), Some(Tick(10))),
        Tick(40)
    );
    for qualification in [
        &traits.enumeration.qualification,
        &traits.completion.qualification,
        &traits.metadata.qualification,
    ] {
        assert_eq!(
            qualification.application,
            BrowserQualificationState::NotQualified
        );
    }
    assert!(
        fixture
            .driver
            .source_traits(&directory_binding(b"/a\nb"))
            .is_err()
    );
}

#[test]
fn certificate_roots_must_parse() {
    let error = tls::base_config(
        &FtpsTrust::Roots(vec![CertificateDer::from(vec![0x30, 0x00])]),
        TlsProfile::default(),
        None,
    );
    assert!(error.is_err());
    assert!(tls::base_config(&FtpsTrust::Roots(Vec::new()), TlsProfile::default(), None).is_err());
}

// ------------------------------------------------------------------------
// WP11b review fixes. Each test names the review_ reproduction it replaces.
// ------------------------------------------------------------------------

/// P1-1 (was `review_a_data_connection_certificate_is_reported_like_a_control_change`):
/// a data connection whose full handshake presents another certificate
/// than the pinned control leaf is never reported (the reporter sees only
/// the control connection's Matched) and fails as a NotQualified endpoint
/// with its own finding, after USER/PASS went over the verified control
/// connection.
#[tokio::test]
async fn a_data_connection_certificate_is_never_reported_and_is_not_qualified() {
    let reports = Arc::new(RecordedCertificates::default());
    let fixture = reporting_fixture(
        Script {
            require_session_reuse: false,
            ..Script::default()
        },
        |server| FtpsTrust::PinnedLeafSha256(sha256(server.pki.leaf.as_ref())),
        reports.clone(),
    )
    .await;
    let control = sha256(fixture.server.pki.leaf.as_ref());
    let data = sha256(fixture.server.rotate_data_certificate().as_ref());
    assert_ne!(control, data);
    let run = list(&fixture, 1).await;
    assert_eq!(
        run.terminal.failure(),
        Some(BrowserErrorCode::UnsupportedPath)
    );
    assert_eq!(
        run.facts.failure.unwrap().detail,
        FtpDetail::DataCertificateMismatch
    );
    assert_eq!(
        fixture.driver.qualification_finding(),
        Some(FtpQualificationFinding::DataCertificateMismatch)
    );
    assert!(
        fixture.server.sent_credentials(),
        "USER/PASS already went over the verified control connection"
    );
    assert_eq!(
        reports.decisions(),
        [(CertificateDecision::Matched, control)],
        "only the control connection reports"
    );
    assert_released(&fixture, &run).await;
}

/// P2-1 (was `review_a_pinned_leaf_without_its_key_is_reported_as_matched`):
/// a peer that presents the pinned certificate's DER without holding its
/// key fails the handshake signature before any decision: nothing is
/// reported, nothing secret is sent, and the failure says the key was not
/// proven.
#[tokio::test]
async fn a_pinned_leaf_without_its_key_is_never_reported_as_matched() {
    let reports = Arc::new(RecordedCertificates::default());
    let fixture = reporting_fixture(
        Script::default(),
        |server| FtpsTrust::PinnedLeafSha256(sha256(server.pki.leaf.as_ref())),
        reports.clone(),
    )
    .await;
    let pinned = fixture.server.pki.leaf.clone();
    let impostor = super::test_pki::pki();
    fixture.server.serve_identity(
        fake_server::keyless_acceptor(vec![pinned.clone()], &impostor.key),
        pinned,
    );
    let run = list(&fixture, 1).await;
    assert_eq!(run.terminal.failure(), Some(BrowserErrorCode::TrustChanged));
    assert_eq!(
        run.facts.failure.unwrap().detail,
        FtpDetail::CertificateKeyNotProven(FtpStep::ControlTls)
    );
    assert!(!fixture.server.sent_credentials());
    assert_eq!(reports.decisions(), [], "no decision without proof of key");
    assert_released(&fixture, &run).await;
}

/// P2-1 (was `review_a_confirmable_v1_certificate_never_completes_a_handshake`):
/// an X.509 v1 leaf, which webpki cannot use to verify a handshake, is never
/// offered as a first contact (so it can never be pinned and then fail every
/// handshake), and a pin of it refuses the same way without a Matched report.
#[tokio::test]
async fn a_certificate_that_cannot_verify_a_handshake_is_never_offered_or_matched() {
    let legacy = super::test_pki::v1_leaf();
    let serve_legacy = |server: &FakeServer| {
        server.serve_identity(
            fake_server::keyless_acceptor(vec![legacy.leaf.clone()], &legacy.key),
            legacy.leaf.clone(),
        );
    };
    let first = Arc::new(RecordedCertificates::default());
    let fixture =
        reporting_fixture(Script::default(), |_| FtpsTrust::Unpinned, first.clone()).await;
    serve_legacy(&fixture.server);
    let run = list(&fixture, 1).await;
    assert_eq!(run.terminal.failure(), Some(BrowserErrorCode::TrustChanged));
    assert_eq!(
        run.facts.failure.unwrap().detail,
        FtpDetail::CertificateUnusable(FtpStep::ControlTls)
    );
    assert_eq!(first.decisions(), [], "never offered for confirmation");
    assert_released(&fixture, &run).await;

    let pin = sha256(legacy.leaf.as_ref());
    let after = Arc::new(RecordedCertificates::default());
    let pinned = reporting_fixture(
        Script::default(),
        |_| FtpsTrust::PinnedLeafSha256(pin),
        after.clone(),
    )
    .await;
    serve_legacy(&pinned.server);
    let run = list(&pinned, 2).await;
    assert_eq!(
        run.facts.failure.unwrap().detail,
        FtpDetail::CertificateUnusable(FtpStep::ControlTls)
    );
    assert_eq!(
        after.decisions(),
        [],
        "no Matched before a verified signature"
    );
    assert!(!pinned.server.sent_credentials());
    assert_released(&pinned, &run).await;
}

/// The MLST probe of the Mounted Root Check's Driver (WP11b review ruling on
/// deviation 4): a directory is listed, a non-directory never is, and its
/// entry kind is kept; Browser Drivers never probe.
#[tokio::test]
async fn the_check_driver_types_the_path_with_mlst_before_listing() {
    let probe = |mlst: &'static [u8]| async move {
        let fixture = setup(
            Script {
                mlst_reply: mlst.to_vec(),
                ..Script::default()
            },
            Config::default(),
        )
        .await;
        let driver = FtpDriver::new(
            FtpDriverConfig {
                mlst_root_probe: true,
                endpoint: FtpsEndpoint::new(
                    "127.0.0.1",
                    fixture.server.addr.port(),
                    FtpsMode::Explicit,
                )
                .unwrap(),
                trust: FtpsTrust::Roots(vec![fixture.server.pki.ca.clone()]),
                reporter: None,
                binding: binding(),
                capability_epoch: CapabilityEpoch(1),
                limits: FtpProtocolLimits::prototype().for_mlst_probe(),
                passive: PassivePolicy::EpsvThenPasv,
                max_operations: 1,
                tls: TlsProfile::default(),
            },
            StaticCredentials::new(PASSWORD),
            Arc::clone(&fixture.clock),
        )
        .unwrap();
        let fixture = Fixture { driver, ..fixture };
        let run = list(&fixture, 1).await;
        let commands = fixture.server.commands();
        (run, fixture.driver.root_probe(), commands)
    };
    let (run, probe_result, commands) =
        probe(b"250-Listing /dir\r\n type=dir;perm=el; /dir\r\n250 End\r\n").await;
    assert!(matches!(run.terminal, Terminal::End(_)));
    assert_eq!(probe_result, Some(RootProbe::Directory));
    assert!(commands.iter().any(|line| line == "MLST /dir"));
    assert!(commands.iter().any(|line| line == "MLSD /dir"));
    let (run, probe_result, commands) =
        probe(b"250-Listing /dir\r\n type=file;size=3; /dir\r\n250 End\r\n").await;
    assert_eq!(run.facts.failure.unwrap().detail, FtpDetail::NotDirectory);
    assert_eq!(
        probe_result,
        Some(RootProbe::NotDirectory(BrowserEntryKind::File))
    );
    assert!(!commands.iter().any(|line| line.starts_with("MLSD")));
    let (run, probe_result, _) = probe(b"550 No such file\r\n").await;
    assert_eq!(run.terminal.failure(), Some(BrowserErrorCode::UnknownCause));
    assert_eq!(probe_result, None);
    let (run, probe_result, _) = probe(b"502 Not implemented\r\n").await;
    assert!(matches!(run.terminal, Terminal::End(_)));
    assert_eq!(probe_result, Some(RootProbe::Unavailable));
    // A Browser Driver never sends MLST.
    let browser = setup(Script::default(), Config::default()).await;
    let _ = list(&browser, 1).await;
    assert!(
        !browser
            .server
            .commands()
            .iter()
            .any(|line| line.starts_with("MLST"))
    );
}

/// The MLST fact line is parsed with the MLSD fact rules; the pathname is
/// never used, and an unreadable line is no answer.
#[test]
fn mlst_fact_lines_name_the_type_and_nothing_else() {
    let limits = FtpProtocolLimits::prototype();
    let kind = |text: &[u8]| super::mlsd::mlst_kind(text, &limits);
    assert_eq!(kind(b"250-x\n type=dir; /a b\n250 End"), Some(None));
    assert_eq!(kind(b"250-x\n type=cdir; /a\n250 End"), Some(None));
    assert_eq!(
        kind(b"250-x\n type=file;size=1; /a\n250 End"),
        Some(Some(BrowserEntryKind::File))
    );
    assert_eq!(
        kind(b"250-x\n Type=OS.unix=symlink; /a\n250 End"),
        Some(Some(BrowserEntryKind::Symlink))
    );
    assert_eq!(
        kind(b"250-x\n size=1; /a\n250 End"),
        Some(Some(BrowserEntryKind::Unknown)),
        "no type fact"
    );
    for unreadable in [
        &b"250 End"[..],
        b"250-x\ntype=dir; /a\n250 End",
        b"250-x\n  type=dir; /a\n250 End",
        b"250-x\n type=dir\n250 End",
        b"250-x\n type=dir; \n250 End",
        b"250-x\n type; /a\n250 End",
    ] {
        assert_eq!(kind(unreadable), None, "{unreadable:?}");
    }
}
