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
use super::transport::{ConnectFailure, ConnectRequest, SftpConnection, SftpTransport};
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
    dispatches: HashMap<u64, RegisteredTicket<DispatchFacts>>,
    cleanups: HashMap<u64, RegisteredTicket<CleanupAction>>,
    intents: Vec<AccessAction>,
    observed: u64,
    refused: u64,
    invalid: u64,
    cleanup_admitted: Vec<CleanupAction>,
    cleanup_cost: WorkCost,
    settled: Vec<SettlementFacts>,
}

/// Registers every ticket once, validates its exact facts on completion and
/// returns Observed evidence; knobs refuse completions or cleanup.
pub(super) struct TestAuthority {
    clock: Arc<dyn SftpClock>,
    next_id: AtomicU64,
    sequence: AtomicU64,
    /// Refuse every completion after this many Observed ones.
    pub refuse_after: Option<u64>,
    /// Cleanup tickets admitted before refusing (None: unlimited).
    pub cleanup_allowance: Option<usize>,
    state: Mutex<AuthorityState>,
}

const AUTHORITY: AuthorityId = AuthorityId(7);

impl TestAuthority {
    pub(super) fn new(clock: Arc<dyn SftpClock>) -> Self {
        Self {
            clock,
            next_id: AtomicU64::new(1),
            sequence: AtomicU64::new(1),
            refuse_after: None,
            cleanup_allowance: None,
            state: Mutex::default(),
        }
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
            if refuse_after.is_some_and(|after| state.observed >= after) {
                state.refused += 1;
                return CompletionDecision::Refused(RefusedResult {
                    operation: ticket.operation,
                    dispatch: ticket.id,
                    failure: BrowserFailure {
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
        self.with(|state| {
            if allowance.is_some_and(|allowance| state.cleanup_admitted.len() >= allowance) {
                return Err(BrowserFailure {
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
                allowance: CleanupAllowance {
                    calls: 8,
                    bytes: 64 * 1024,
                    tasks: 1,
                    deadline: Tick(u64::MAX),
                },
            })
        })
    }

    fn complete_cleanup(&self, ticket: CleanupTicket, cost: WorkCost) -> Result<(), TicketRefusal> {
        self.with(|state| {
            validate_registered_ticket(state.cleanups.get(&ticket.id.0), &ticket.action)?;
            if let Some(registered) = state.cleanups.get_mut(&ticket.id.0) {
                registered.consumed = true;
            }
            state.cleanup_cost.cleanup_calls += cost.cleanup_calls;
            Ok(())
        })
    }

    fn settle_operation(&self, operation: OperationId, facts: SettlementFacts) -> Settlement {
        self.with(|state| state.settled.push(facts.clone()));
        Settlement {
            operation,
            facts,
            remaining: None,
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
}

pub(super) type Script = Box<dyn FnMut(&Request, &mut Vec<Request>) -> Vec<Vec<u8>> + Send>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum ChannelEvent {
    Request(u8),
    Eof,
    Close,
}

pub(super) type ChannelLog = Arc<Mutex<Vec<ChannelEvent>>>;

pub(super) struct MemPipe {
    to_server: mpsc::UnboundedSender<Vec<u8>>,
    from_server: mpsc::UnboundedReceiver<PipeEvent>,
    log: ChannelLog,
    eof_reply: Option<mpsc::UnboundedSender<PipeEvent>>,
}

impl Pipe for MemPipe {
    async fn send(&mut self, frame: &[u8]) -> Result<(), PipeError> {
        self.log
            .lock()
            .unwrap()
            .push(ChannelEvent::Request(frame[4]));
        self.to_server.send(frame.to_vec()).map_err(|_| PipeError)
    }

    async fn recv(&mut self) -> PipeEvent {
        self.from_server.recv().await.unwrap_or(PipeEvent::Closed)
    }

    async fn send_eof(&mut self) -> Result<(), PipeError> {
        self.log.lock().unwrap().push(ChannelEvent::Eof);
        // OpenSSH's sftp-server exits on stdin EOF and sshd closes the channel.
        if let Some(reply) = self.eof_reply.take() {
            let _ = reply.send(PipeEvent::Closed);
        }
        Ok(())
    }

    async fn send_close(&mut self) -> Result<(), PipeError> {
        self.log.lock().unwrap().push(ChannelEvent::Close);
        Ok(())
    }
}

fn serve(
    mut script: Script,
    log: ChannelLog,
    bytes: Arc<AtomicU64>,
    silent_close: bool,
) -> MemPipe {
    let (to_server, mut server_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let (server_tx, from_server) = mpsc::unbounded_channel::<PipeEvent>();
    let eof_reply = (!silent_close).then(|| server_tx.clone());
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Some(request) = server_rx.recv().await {
            let kind = request[4];
            let replies = if kind == wire::FXP_INIT {
                vec![frame(wire::FXP_VERSION, None, &3u32.to_be_bytes())]
            } else {
                let id = u32::from_be_bytes(request[5..9].try_into().unwrap());
                let length = u32::from_be_bytes(request[9..13].try_into().unwrap()) as usize;
                let request = Request {
                    kind,
                    id,
                    argument: request[13..13 + length].to_vec(),
                };
                script(&request, &mut held)
            };
            for reply in replies {
                bytes.fetch_add(reply.len() as u64, Ordering::SeqCst);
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
    pub log: ChannelLog,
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
            log: ChannelLog::default(),
        }
    }

    pub(super) fn pin(&self) -> HostKeyPin {
        HostKeyPin::confirm(&self.host_key)
    }

    pub(super) fn channel_log(&self) -> Vec<ChannelEvent> {
        self.log.lock().unwrap().clone()
    }
}

pub(super) struct MemConnection {
    transport: Arc<MemTransportShared>,
    observed: ObservedHostKey,
    watch: ExitWatch,
    guard: Option<ExitGuard>,
    bytes: Arc<AtomicU64>,
}

/// The parts of a MemTransport a connection reaches after connect.
pub(super) struct MemTransportShared {
    script: Mutex<Option<Script>>,
    log: ChannelLog,
    silent_close: bool,
    hold_exit: bool,
    held: Arc<Mutex<Vec<ExitGuard>>>,
    closed_gracefully: Arc<AtomicBool>,
}

/// `SftpTransport` for an `Arc<MemTransport>` so a test keeps a handle.
pub(super) struct SharedMem(
    pub Arc<MemTransport>,
    pub Arc<Mutex<Vec<ExitGuard>>>,
    pub Arc<AtomicBool>,
);

impl SharedMem {
    pub(super) fn new(transport: MemTransport) -> Self {
        Self(Arc::new(transport), Arc::default(), Arc::default())
    }
}

impl SftpTransport for SharedMem {
    type Connection = MemConnection;

    async fn connect(&self, request: ConnectRequest<'_>) -> Result<MemConnection, ConnectFailure> {
        let transport = &self.0;
        transport.connects.fetch_add(1, Ordering::SeqCst);
        let observed = transport.host_key.clone();
        let decision = trust::decide(request.grant.pin.as_ref(), &observed);
        if !decision.accepts() {
            return Err(ConnectFailure {
                failure: BrowserFailure {
                    code: BrowserErrorCode::TrustChanged,
                    limiting_axis: None,
                },
                host_key: Some((observed, decision)),
                authentication_attempted: false,
                source_bytes: 128,
                pending: None,
            });
        }
        if transport.refuse_authentication {
            return Err(ConnectFailure {
                failure: BrowserFailure {
                    code: BrowserErrorCode::Unauthorized,
                    limiting_axis: None,
                },
                host_key: Some((observed, decision)),
                authentication_attempted: true,
                source_bytes: 256,
                pending: None,
            });
        }
        let (watch, guard) = exit_pair(LiveResources {
            sockets: 1,
            tasks: 1,
            ..LiveResources::default()
        });
        let script = transport.script.lock().unwrap().take();
        Ok(MemConnection {
            transport: Arc::new(MemTransportShared {
                script: Mutex::new(script),
                log: Arc::clone(&transport.log),
                silent_close: transport.silent_close,
                hold_exit: transport.hold_exit,
                held: Arc::clone(&self.1),
                closed_gracefully: Arc::clone(&self.2),
            }),
            observed,
            watch,
            guard: Some(guard),
            bytes: Arc::new(AtomicU64::new(512)),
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
                code: BrowserErrorCode::Protocol,
                limiting_axis: None,
            })?;
        Ok(serve(
            script,
            Arc::clone(&self.transport.log),
            Arc::clone(&self.bytes),
            self.transport.silent_close,
        ))
    }

    fn source_bytes(&self) -> u64 {
        self.bytes.load(Ordering::SeqCst)
    }

    fn sent_bytes(&self) -> u64 {
        0
    }

    fn fault(&self) -> Option<BrowserFailure> {
        None
    }

    fn live(&self) -> LiveResources {
        self.watch.live()
    }

    async fn close(mut self, graceful: bool, _deadline: Instant) -> Option<ExitWatch> {
        self.transport
            .closed_gracefully
            .store(graceful, Ordering::SeqCst);
        let guard = self.guard.take();
        if self.transport.hold_exit {
            self.transport.held.lock().unwrap().extend(guard);
            Some(self.watch.clone())
        } else {
            drop(guard);
            None
        }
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
        backpressure_deadline: Tick(u64::MAX / 4),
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
    let clock: Arc<dyn SftpClock> = Arc::new(MonotonicClock::new());
    let shared = SharedMem::new(transport);
    let handle = Arc::clone(&shared.0);
    let held = Arc::clone(&shared.1);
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
        stats.late_replies >= 1,
        "read-ahead replies arrive after stop"
    );
    assert!(
        settlement.facts.cost.late_bytes > 0,
        "late replies stay charged"
    );
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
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
    let clock: Arc<dyn SftpClock> = Arc::new(MonotonicClock::new());
    let shared = SharedMem::new(transport);
    let transport = Arc::clone(&shared.0);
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
    assert!(
        settlement.facts.cost.cleanup_calls >= 3,
        "CLOSE, EOF and the forced CLOSE are charged"
    );
}

#[tokio::test]
async fn exhausted_cleanup_sends_no_cleanup_traffic_and_keeps_costs() {
    let script = readdir_script(vec![vec![b"a"], vec![b"b"], vec![b"c"], vec![b"d"]]);
    let transport = MemTransport::new(script);
    let pin = transport.pin();
    let clock: Arc<dyn SftpClock> = Arc::new(MonotonicClock::new());
    let shared = SharedMem::new(transport);
    let transport = Arc::clone(&shared.0);
    let graceful = Arc::clone(&shared.2);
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
    assert!(
        stats.abandoned_requests >= 1,
        "unanswered dispatches still complete once"
    );
    assert_eq!(authority.outstanding_dispatches(), 0);
    // Local retirement still ends the connection; work cost is not refunded.
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
    assert!(settlement.facts.cost.logical_requests >= 3);
    assert_eq!(settlement.facts.cost.authentications, 1);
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
    let clock: Arc<dyn SftpClock> = Arc::new(MonotonicClock::new());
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
            DriverStep::Probe(result) => findings.push(result),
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
    let now = driver.shared.clock.now();
    let short = BatchDemand {
        backpressure_deadline: Tick(now.0 + 20),
        ..demand()
    };
    assert!(matches!(operation.next(short).await, DriverStep::Batch(_)));
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Failed(BrowserFailure {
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
                    code: BrowserErrorCode::Protocol,
                    limiting_axis: Some(BrowserLimitReason::ProtocolInput)
                })
            ),
            "{hostile}"
        );
        let settlement = operation
            .finish(FinishReason::Failed(BrowserFailure {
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
            7 => foreign.capability_epoch = CapabilityEpoch(9),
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
    let clock: Arc<dyn SftpClock> = Arc::new(MonotonicClock::new());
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

#[allow(dead_code)]
fn _exit_watch_is_send(watch: ExitWatch) -> impl Send {
    watch
}
