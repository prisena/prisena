//! Deterministic admitted-status fixtures, not a replacement protobuf/GSS
//! transport. The leaf's own tests prove preflight and real ServerCursor order.
//! These tests prove browser lifecycle, payment, projection and RPC intent.
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use prisena_hdfs_nn::{EntryKind, Failure as NnFailure, LimitReason as NnLimit, ListingEntry};

use super::*;

mod leaf_fixture;
mod review_tests;
mod second_review_tests;

#[derive(Default)]
struct Clock {
    now: AtomicU64,
    changed: Notify,
}
impl Clock {
    fn tick(&self) -> Tick {
        Tick(self.now.load(Ordering::SeqCst))
    }
    fn advance(&self, amount: u64) {
        self.now.fetch_add(amount, Ordering::SeqCst);
        self.changed.notify_waiters();
    }
}

#[derive(Default)]
struct PoolState {
    channels: usize,
    background: usize,
    priority_waiters: usize,
}
#[derive(Default)]
struct Pool {
    state: Mutex<PoolState>,
    changed: Notify,
}

#[derive(Default)]
struct AccountState {
    cost: WorkCost,
    live: LiveResources,
    peak_bytes: u64,
    refuse_projection: bool,
    refuse_control: bool,
}
#[derive(Default, Clone)]
struct Account(Arc<Mutex<AccountState>>);
impl RetainedOwnership for Account {
    fn live_resources(&self) -> LiveResources {
        self.0.lock().unwrap().live
    }
}
impl Account {
    fn pay(&self, bytes: usize) -> Payment {
        let mut state = self.0.lock().unwrap();
        state.live.bytes += bytes as u64;
        state.peak_bytes = state.peak_bytes.max(state.live.bytes);
        Payment {
            account: self.clone(),
            bytes: bytes as u64,
        }
    }
}
struct Payment {
    account: Account,
    bytes: u64,
}
impl RetainedOwnership for Payment {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: self.bytes,
            ..LiveResources::default()
        }
    }
}
impl Drop for Payment {
    fn drop(&mut self) {
        self.account.0.lock().unwrap().live.bytes -= self.bytes;
    }
}
impl DiscoveryAccount for Account {
    type ControlPayment = Payment;
    fn reserve_control(&self, bytes: usize) -> Result<Self::ControlPayment, BrowserFailure> {
        if self.0.lock().unwrap().refuse_control {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        Ok(self.pay(bytes))
    }
    fn cost(&self) -> WorkCost {
        self.0.lock().unwrap().cost
    }
    fn record(&self, delta: WorkCost) {
        let mut state = self.0.lock().unwrap();
        let cost = &mut state.cost;
        cost.authentications += delta.authentications;
        cost.logical_requests += delta.logical_requests;
        cost.physical_attempts += delta.physical_attempts;
        cost.retries += delta.retries;
        cost.read_ahead += delta.read_ahead;
        cost.source_bytes += delta.source_bytes;
        cost.late_bytes += delta.late_bytes;
        cost.decoded_bytes += delta.decoded_bytes;
        cost.entries += delta.entries;
        cost.cleanup_calls += delta.cleanup_calls;
        cost.cleanup_bytes += delta.cleanup_bytes;
    }
    fn reserve_projection(
        &self,
        bytes: usize,
    ) -> Result<Box<dyn RetainedOwnership>, BrowserFailure> {
        if self.0.lock().unwrap().refuse_projection {
            return Err(limited(BrowserLimitReason::Bytes));
        }
        if self.live_resources().bytes + bytes as u64
            > HDFS_DISCOVERY_CEILINGS.retained_host_discovery_bytes as u64
        {
            return Err(limited(BrowserLimitReason::Bytes));
        }
        Ok(Box::new(self.pay(bytes)))
    }
}

struct Channel {
    pool: Arc<Pool>,
    background: bool,
    account: Account,
}
impl RetainedOwnership for Channel {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            permits: 1,
            ..LiveResources::default()
        }
    }
}
impl Drop for Channel {
    fn drop(&mut self) {
        let mut pool = self.pool.state.lock().unwrap();
        pool.channels -= 1;
        pool.background -= usize::from(self.background);
        self.account.0.lock().unwrap().live.permits -= 1;
        self.pool.changed.notify_waiters();
    }
}

enum Event {
    Open(Result<Option<NonZeroU64>, NnFailure>),
    Batch {
        entries: Vec<ListingEntry>,
        remaining: u32,
        delay: u64,
        bytes: u64,
    },
    Error(NnFailure),
    LimitAfterInspection(u64, NnLimit),
    TraversalError(policy::TraversalLimit),
}
enum Login {
    Ready { life: u64, delay: u64 },
    Fail(AcquisitionError),
    LateFailure(AcquisitionError),
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Rpc {
    GetFileInfo,
    GetListing { marker: Vec<u8> },
}
#[derive(Default)]
struct Fixture {
    events: Mutex<VecDeque<Event>>,
    logins: Mutex<VecDeque<Login>>,
    calls: Mutex<Vec<(Rpc, Tick)>>,
    acquisitions: AtomicU64,
    refuse_control: AtomicBool,
    retired: AtomicU64,
    retire_wait_ms: AtomicU64,
    retire_waits: Mutex<Vec<CleanupAllowance>>,
    accounts: Mutex<Vec<Arc<Account>>>,
}
struct MockRuntime {
    clock: Arc<Clock>,
    pool: Arc<Pool>,
    fixture: Arc<Fixture>,
}
impl Runtime for MockRuntime {
    type Account = Account;
    type Nn = MockNn;

    async fn reserve(
        &self,
        request: &PreparationRequest,
        stop: &HdfsStop,
    ) -> PreparationResult<Reservation<Account>> {
        let background = matches!(
            request.scheduling_class,
            BrowserInterest::BackgroundCalibration | BrowserInterest::BackgroundRecognition
        );
        loop {
            let changed = self.pool.changed.notified();
            let clock_changed = self.clock.changed.notified();
            tokio::pin!(changed, clock_changed);
            changed.as_mut().enable();
            clock_changed.as_mut().enable();
            if stop.is_stopped() || self.now() >= request.reservation_deadline {
                return Err(preparation_failure(
                    request,
                    failure(BrowserErrorCode::Cancelled),
                    WorkCost::default(),
                    None,
                ));
            }
            {
                let mut pool = self.pool.state.lock().unwrap();
                if pool.channels < 4
                    && (!background
                        || (pool.channels < 3
                            && pool.background == 0
                            && pool.priority_waiters == 0))
                {
                    pool.channels += 1;
                    pool.background += usize::from(background);
                    let account = Arc::new(Account::default());
                    {
                        let mut state = account.0.lock().unwrap();
                        state.live.permits = 1;
                        state.refuse_control = self.fixture.refuse_control.load(Ordering::SeqCst);
                    }
                    self.fixture
                        .accounts
                        .lock()
                        .unwrap()
                        .push(Arc::clone(&account));
                    return Ok(Reservation {
                        ownership: Box::new(Channel {
                            pool: Arc::clone(&self.pool),
                            background,
                            account: (*account).clone(),
                        }),
                        account,
                    });
                }
            }
            tokio::select! { _ = changed => {}, _ = clock_changed => {}, _ = stop.changed() => {} }
        }
    }
    async fn acquire(
        &self,
        _: &PreparationRequest,
        deadline: Tick,
        connect_timeout: Duration,
        account: &Arc<Account>,
        _: &HdfsStop,
    ) -> Result<Acquired<MockNn>, AcquisitionFailure> {
        let id = self.fixture.acquisitions.fetch_add(1, Ordering::SeqCst) + 1;
        assert_eq!(connect_timeout, Duration::from_secs(5));
        account.record(WorkCost {
            physical_attempts: 1,
            source_bytes: 100,
            ..WorkCost::default()
        });
        let login = self
            .fixture
            .logins
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Login::Ready {
                life: 60_000,
                delay: 0,
            });
        match login {
            Login::LateFailure(error) => {
                self.clock.advance(15_000);
                Err(AcquisitionFailure {
                    error,
                    retained: None,
                })
            }
            Login::Fail(error) => Err(AcquisitionFailure {
                error,
                retained: None,
            }),
            Login::Ready { life, delay } => {
                let expires = Tick(self.now().0 + life);
                self.clock.advance(delay);
                let connect_deadline = add(self.now(), connect_timeout)
                    .unwrap()
                    .min(deadline)
                    .min(expires);
                assert!(connect_deadline <= deadline);
                Ok(Acquired {
                    generation: Generation {
                        id: GenerationId(id),
                        expires: Some(expires),
                    },
                    nn: MockNn {
                        fixture: Arc::clone(&self.fixture),
                        clock: Arc::clone(&self.clock),
                        account: Arc::clone(account),
                        _credential: account.pay(256),
                        traversal: id,
                    },
                })
            }
        }
    }
}

struct MockCursor {
    traversal: u64,
    marker: Vec<u8>,
    _payment: Payment,
}
struct MockListing {
    entries: Vec<ListingEntry>,
    offset: usize,
    remaining: u32,
    cursor: Option<MockCursor>,
    _payment: Payment,
}
impl Listing for MockListing {
    type Cursor = MockCursor;
    fn entries(&self) -> &[ListingEntry] {
        &self.entries[self.offset..(self.offset + 500).min(self.entries.len())]
    }
    fn total_entries(&self) -> usize {
        self.entries.len()
    }
    fn remaining(&self) -> u32 {
        self.remaining
    }
    fn next_page(&mut self) -> bool {
        if self.offset + 500 >= self.entries.len() {
            return false;
        }
        self.offset += 500;
        true
    }
    fn take_server_cursor(&mut self) -> Option<Self::Cursor> {
        self.cursor.take()
    }
}
struct MockNn {
    fixture: Arc<Fixture>,
    clock: Arc<Clock>,
    account: Arc<Account>,
    _credential: Payment,
    traversal: u64,
}
impl NameNode for MockNn {
    type Closing = MockRetiring;
    type Directory = ();
    type Listing = MockListing;
    async fn open_directory(
        &mut self,
        _: &HdfsAbsolutePath,
        attempt: Attempt,
        _: &HdfsStop,
    ) -> Result<Opened<()>, NnError> {
        self.fixture
            .calls
            .lock()
            .unwrap()
            .push((Rpc::GetFileInfo, attempt.deadline));
        self.account.record(WorkCost {
            source_bytes: 100,
            ..WorkCost::default()
        });
        match self.fixture.events.lock().unwrap().pop_front().unwrap() {
            Event::Open(result) => result
                .map(|file_id| Opened {
                    directory: (),
                    file_id,
                })
                .map_err(NnError::from),
            _ => panic!("fixture expected existing leaf getFileInfo"),
        }
    }
    async fn list(
        &mut self,
        input: ListInput<(), MockCursor>,
        attempt: Attempt,
        _: &HdfsStop,
    ) -> Result<MockListing, NnError> {
        let marker = match input {
            ListInput::First(()) => Vec::new(),
            ListInput::Continue(cursor) => {
                assert_eq!(cursor.traversal, self.traversal);
                cursor.marker.clone()
            }
        };
        assert!(attempt.remaining_attempts > 0);
        self.fixture
            .calls
            .lock()
            .unwrap()
            .push((Rpc::GetListing { marker }, attempt.deadline));
        match self.fixture.events.lock().unwrap().pop_front().unwrap() {
            Event::Error(error) => {
                self.account.record(WorkCost {
                    source_bytes: 100,
                    ..WorkCost::default()
                });
                Err(error.into())
            }
            Event::TraversalError(limit) => Err(NnError::Traversal(limit)),
            Event::LimitAfterInspection(entries, reason) => {
                self.account.record(WorkCost {
                    entries,
                    source_bytes: 100,
                    ..WorkCost::default()
                });
                Err(NnFailure::Limit(reason).into())
            }
            Event::Batch {
                entries,
                remaining,
                delay,
                bytes,
            } => {
                self.clock.advance(delay);
                let bytes = bytes.min(attempt.remaining_socket_bytes);
                self.account.record(WorkCost {
                    source_bytes: bytes,
                    decoded_bytes: bytes,
                    entries: entries.len() as u64,
                    ..WorkCost::default()
                });
                let payment = self.account.pay(1024 + entries.len() * 256);
                let cursor = (remaining > 0).then(|| MockCursor {
                    traversal: self.traversal,
                    marker: entries.last().unwrap().name.as_bytes().to_vec(),
                    _payment: self.account.pay(512),
                });
                Ok(MockListing {
                    entries,
                    offset: 0,
                    remaining,
                    cursor,
                    _payment: payment,
                })
            }
            _ => panic!("fixture expected getListing(false)"),
        }
    }
    fn close(self) -> Option<MockRetiring> {
        self.fixture.retired.fetch_add(1, Ordering::SeqCst);
        let remaining_ms = self.fixture.retire_wait_ms.load(Ordering::SeqCst);
        if remaining_ms == 0 {
            return None;
        }
        self.account.0.lock().unwrap().live.tasks += 1;
        Some(MockRetiring {
            nn: self,
            remaining_ms,
        })
    }
}

struct MockRetiring {
    nn: MockNn,
    remaining_ms: u64,
}
impl RetainedOwnership for MockRetiring {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            tasks: 1,
            ..self.nn._credential.live_resources()
        }
    }
}
impl Drop for MockRetiring {
    fn drop(&mut self) {
        self.nn.account.0.lock().unwrap().live.tasks -= 1;
    }
}
impl RetiringNameNode for MockRetiring {
    async fn retire(mut self, allowance: CleanupAllowance) -> Retirement {
        self.nn.fixture.retire_waits.lock().unwrap().push(allowance);
        assert!(allowance.tasks > 0);
        let waited = self
            .remaining_ms
            .min(allowance.deadline.0.saturating_sub(self.nn.clock.tick().0));
        self.nn.clock.advance(waited);
        self.remaining_ms -= waited;
        Retirement {
            cost: WorkCost {
                cleanup_bytes: allowance.bytes.min(4),
                ..WorkCost::default()
            },
            waited_tasks: 1,
            remaining: (self.remaining_ms > 0)
                .then(|| Box::new(self) as Box<dyn RetainedOwnership>),
        }
    }
}

struct Authority {
    clock: Arc<Clock>,
    tickets: Mutex<HashMap<u64, RegisteredTicket<DispatchTicket>>>,
    next: AtomicU64,
    retained: Mutex<Option<Box<dyn RetainedOwnership>>>,
    cleanup_allowance: Mutex<Option<CleanupAllowance>>,
    cleanup_costs: Mutex<Vec<WorkCost>>,
}
fn copy_ticket(t: &DispatchTicket) -> DispatchTicket {
    DispatchTicket {
        id: t.id,
        authority: t.authority,
        operation: t.operation,
        owner: t.owner.clone(),
        directory_epoch: t.directory_epoch,
        capability_epoch: t.capability_epoch,
        generation: t.generation,
        dispatched_at: t.dispatched_at,
        deadline: t.deadline,
        rule: t.rule,
    }
}
impl OperationAuthority for Authority {
    fn clock(&self) -> &dyn crate::workspace_browser::contract::BrowserClock {
        self
    }
    fn admit_delivery(&self, ticket: &DispatchTicket) -> Result<(), Box<RefusedResult>> {
        if true && self.clock().now() < ticket.deadline {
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
        op: &OperationSlice,
        intent: RequestIntent,
    ) -> Result<DispatchTicket, BrowserFailure> {
        let now = self.clock.tick();
        let deadline = op.completion_rule.attempt_deadline(
            intent.requested_deadline,
            op.deadline,
            op.generation.and_then(|g| g.expires),
        );
        if now >= deadline {
            return Err(failure(BrowserErrorCode::Expired));
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        let ticket = DispatchTicket {
            id: DispatchId(id),
            authority: AuthorityId(1),
            operation: op.id,
            owner: op.owner.clone(),
            directory_epoch: op.directory.directory_epoch,
            capability_epoch: op.capability_epoch,
            generation: op.generation.map(|g| g.id),
            dispatched_at: now,
            deadline,
            rule: op.completion_rule,
        };
        self.tickets.lock().unwrap().insert(
            id,
            RegisteredTicket {
                facts: copy_ticket(&ticket),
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
        let mut tickets = self.tickets.lock().unwrap();
        if let Err(error) = validate_registered_ticket(tickets.get(&ticket.id.0), &ticket) {
            return CompletionDecision::InvalidTicket(error);
        }
        tickets.get_mut(&ticket.id.0).unwrap().consumed = true;
        let error = outcome.result.err().or_else(|| {
            (outcome.completed_at >= ticket.deadline).then(|| failure(BrowserErrorCode::Expired))
        });
        if let Some(error) = error {
            CompletionDecision::Refused(RefusedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                failure: error,
                cost: outcome.cost,
            })
        } else {
            CompletionDecision::Observed(ObservedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                evidence: ObservationEvidence {
                    interval: ObservationInterval {
                        start: ticket.dispatched_at,
                        end: outcome.completed_at,
                    },
                    native_sequence: NativeObservationSequence(ticket.id.0),
                    entry_generation: None,
                    directory_epoch: ticket.directory_epoch,
                    capability_epoch: ticket.capability_epoch,
                },
            })
        }
    }
    fn admit_cleanup(
        &self,
        operation: OperationId,
        action: CleanupAction,
    ) -> Result<CleanupTicket, BrowserFailure> {
        let allowance = self
            .cleanup_allowance
            .lock()
            .unwrap()
            .ok_or_else(|| failure(BrowserErrorCode::Cancelled))?;
        Ok(CleanupTicket {
            id: CleanupDispatchId(1),
            authority: AuthorityId(1),
            operation,
            action,
            allowance,
        })
    }
    fn complete_cleanup(&self, _: CleanupTicket, cost: WorkCost) -> Result<(), TicketRefusal> {
        self.cleanup_costs.lock().unwrap().push(cost);
        Ok(())
    }
    fn settle_operation(
        &self,
        operation: OperationId,
        mut facts: SettlementFacts,
        remaining: Option<Box<dyn RetainedOwnership>>,
    ) -> Settlement {
        let authority_owner = self.retained.lock().unwrap().take();
        let remaining = combine_owners(authority_owner, remaining);
        if remaining.is_some() {
            facts.resources = ResourceSettlement::Quarantined;
            facts.live.tasks += 1;
        }
        Settlement {
            operation,
            facts,
            remaining,
        }
    }
}

struct Harness {
    driver: HdfsDriver<MockRuntime>,
    runtime: Arc<MockRuntime>,
    authority: Arc<Authority>,
}
fn binding() -> BindingRevision {
    BindingRevision {
        connection: "connection".into(),
        revision: "revision".into(),
        binding: "binding".into(),
        endpoint: "nn".into(),
        trust_epoch: 1,
    }
}
fn directory() -> DirectoryBinding {
    DirectoryBinding {
        expected_identity: Some(NativeObjectIdentity::Hdfs {
            file_id: NonZeroU64::new(1).unwrap(),
        }),
        owner: NativeOwner {
            window: OwnerId(1),
            document: OwnerDocumentEpoch(1),
        },
        root: BrowserRootId("root".into()),
        mount_epoch: MountAuthorityEpoch(1),
        directory_epoch: DirectoryBindingEpoch::after(0).unwrap(),
        locator: b"/warehouse".to_vec(),
    }
}
fn harness(events: Vec<Event>) -> Harness {
    let clock = Arc::new(Clock::default());
    let fixture = Arc::new(Fixture::default());
    *fixture.events.lock().unwrap() = events.into();
    let runtime = Arc::new(MockRuntime {
        clock: Arc::clone(&clock),
        pool: Arc::default(),
        fixture,
    });
    let budget = BindingBudget::for_fixture(
        binding(),
        3,
        Duration::from_secs(60),
        Duration::from_secs(1),
    );
    let driver = HdfsDriver::new(
        Arc::clone(&runtime),
        Arc::new(budget),
        directory(),
        CapabilityEpoch(1),
        PolicyEpoch(1),
    );
    Harness {
        driver,
        runtime,
        authority: Arc::new(Authority {
            clock,
            tickets: Mutex::default(),
            next: AtomicU64::new(0),
            retained: Mutex::default(),
            cleanup_allowance: Mutex::default(),
            cleanup_costs: Mutex::default(),
        }),
    }
}
fn request(id: u64) -> PreparationRequest {
    PreparationRequest {
        native_retry_origin: PreparationRetryOrigin::None,
        id: OperationId(id),
        owner: directory().owner,
        pass: PassId(id),
        binding: Some(binding()),
        directory: directory(),
        scope: NativeScope::Directory,
        query: BrowserQuery {
            sort: BrowserSort::SourceOrder,
            name_filter: None,
        },
        purpose: OperationPurpose::InitialEnumeration,
        limits: SliceLimits {
            connect: std::time::Duration::from_secs(5),
            handshake_input_bytes: 8 * 1024 * 1024,
            logical_requests: 64,
            physical_attempts: 192,
            batches: 64,
            entries: 5000,
            source_bytes: 64 * 1024 * 1024,
            retained_bytes: 32 * 1024 * 1024,
            wall: Duration::from_secs(15),
        },
        cleanup: CleanupLimits {
            calls: 1,
            bytes: 0,
            tasks: 1,
            grace: Duration::from_secs(5),
        },
        capability_epoch: CapabilityEpoch(1),
        policy_epoch: PolicyEpoch(1),
        completion_rule: CompletionRule::HdfsGenerationClamped,
        acquisition: BrowserLeaseAcquisition::FreshPerOperation,
        scheduling_class: BrowserInterest::ForegroundDirect,
        reservation_deadline: Tick(120_000),
    }
}
fn demand() -> BatchDemand {
    BatchDemand {
        entries: 500,
        retained_bytes: 1024 * 1024,
        backpressure_budget: std::time::Duration::from_millis(120_000),
    }
}
fn entry(name: &str, kind: EntryKind, file_id: Option<u64>) -> ListingEntry {
    ListingEntry {
        name: name.into(),
        path: None,
        kind,
        length: 10,
        modified_millis: 1234,
        permission: 0o644,
        file_id,
    }
}
fn batch(names: &[&str], remaining: u32) -> Event {
    Event::Batch {
        entries: names
            .iter()
            .map(|name| entry(name, EntryKind::RegularFileHint, Some(100)))
            .collect(),
        remaining,
        delay: 0,
        bytes: 100,
    }
}
fn opened() -> Event {
    Event::Open(Ok(NonZeroU64::new(1)))
}
async fn start(h: &Harness, request: PreparationRequest) -> operation::HdfsOperation<MockRuntime> {
    let stop = h.driver.new_stop_handle(request.id);
    let prepared = h
        .driver
        .prepare(request, stop.clone())
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    h.driver
        .begin(
            prepared,
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            h.authority.clone(),
        )
        .unwrap()
}
async fn collect(op: &mut operation::HdfsOperation<MockRuntime>) -> Vec<String> {
    let mut names = Vec::new();
    loop {
        match op.next(demand()).await {
            DriverStep::Batch(batch) => {
                assert!(batch.entries.len() <= 500);
                assert_eq!(batch.basis, CompletenessBasis::ServerReported);
                names.extend(
                    batch
                        .entries
                        .iter()
                        .map(|entry| String::from_utf8(entry.key.name.bytes().to_vec()).unwrap()),
                );
            }
            DriverStep::End(end) => {
                assert_eq!(
                    end.completed_basis(),
                    Some(CompletenessBasis::ServerReported)
                );
                break;
            }
            DriverStep::Failed(error) => panic!("unexpected failure: {error:?}"),
            _ => panic!("unexpected step"),
        }
    }
    names
}

#[tokio::test]
async fn proposed_v1_prepares_and_delivers_an_hdfs_window() {
    let resolved = crate::workspace_browser::policy::Policy::resolve(&BrowserPolicy::proposed_v1(
        PolicyEpoch(1),
    ))
    .unwrap();
    let h = harness(vec![opened(), batch(&["a"], 0)]);
    let mut requested = request(1);
    (requested.limits, requested.cleanup) = resolved.source_limits(EndpointKind::Hdfs);
    let mut op = start(&h, requested).await;
    let DriverStep::Batch(batch) = op
        .next(BatchDemand {
            entries: resolved.projection.native_batch.count,
            retained_bytes: resolved.projection.native_batch.bytes,
            backpressure_budget: resolved.calibration.stream_backpressure,
        })
        .await
    else {
        panic!("HDFS window")
    };
    assert_eq!(batch.entries[0].key.name.bytes(), b"a");
    op.finish(FinishReason::End).await;
}

#[tokio::test]
async fn retirement_obeys_the_ticket_deadline_and_keeps_an_unexited_owner() {
    let h = harness(vec![]);
    h.runtime
        .fixture
        .retire_wait_ms
        .store(100, Ordering::SeqCst);
    let mut requested = request(1);
    requested.cleanup.bytes = 8;
    let operation = start(&h, requested).await;
    let now = h.runtime.now();
    *h.authority.cleanup_allowance.lock().unwrap() = Some(CleanupAllowance {
        calls: 0,
        bytes: 4,
        tasks: 1,
        deadline: Tick(now.0 + 5),
    });
    let settlement = operation
        .finish(FinishReason::Stopped(StopReason::Cancelled))
        .await
        .settlement;
    assert!(h.runtime.now() <= Tick(now.0 + 5));
    assert_eq!(settlement.facts.resources, ResourceSettlement::Quarantined);
    assert!(settlement.remaining.is_some());
    assert_eq!(settlement.facts.cost.cleanup_bytes, 4);
    let waits = h.runtime.fixture.retire_waits.lock().unwrap();
    assert_eq!(waits.len(), 1);
    assert_eq!(waits[0].bytes, 4);
    assert_eq!(waits[0].tasks, 1);
    assert_eq!(waits[0].deadline, Tick(now.0 + 5));
}

#[tokio::test]
async fn retirement_without_task_credit_only_closes_locally() {
    for allowance in [
        None,
        Some(CleanupAllowance {
            calls: 1,
            bytes: 8,
            tasks: 0,
            deadline: Tick(u64::MAX),
        }),
    ] {
        let h = harness(vec![]);
        h.runtime
            .fixture
            .retire_wait_ms
            .store(100, Ordering::SeqCst);
        *h.authority.cleanup_allowance.lock().unwrap() = allowance;
        let operation = start(&h, request(1)).await;
        let now = h.runtime.now();
        let settlement = operation
            .finish(FinishReason::Stopped(StopReason::Cancelled))
            .await
            .settlement;
        assert_eq!(h.runtime.fixture.retired.load(Ordering::SeqCst), 1);
        assert!(h.runtime.fixture.retire_waits.lock().unwrap().is_empty());
        assert_eq!(h.runtime.now(), now);
        assert_eq!(settlement.facts.resources, ResourceSettlement::Quarantined);
        assert!(settlement.remaining.is_some());
    }
}

#[tokio::test]
async fn one_root_driver_accepts_core_bound_child_directories() {
    let h = harness(vec![
        opened(),
        Event::Batch {
            entries: vec![entry("child", EntryKind::Directory, Some(2))],
            remaining: 0,
            delay: 0,
            bytes: 100,
        },
        Event::Open(Ok(NonZeroU64::new(2))),
        batch(&["inside"], 0),
    ]);
    let mut parent = start(&h, request(1)).await;
    let DriverStep::Batch(batch) = parent.next(demand()).await else {
        panic!("parent batch")
    };
    let child = DirectoryBinding {
        locator: h
            .driver
            .child_locator(&directory(), &batch.entries[0])
            .unwrap()
            .into_bytes(),
        expected_identity: batch.entries[0].identity.clone(),
        directory_epoch: crate::workspace_browser::policy::directory_epoch().unwrap(),
        ..directory()
    };
    assert_eq!(child.locator, b"/warehouse/child");
    h.driver.source_traits(&child).unwrap();
    drop(batch);
    parent.finish(FinishReason::End).await;
    let mut requested = request(2);
    requested.directory = child.clone();
    let mut operation = start(&h, requested).await;
    assert_eq!(collect(&mut operation).await, vec!["inside"]);
    operation.finish(FinishReason::End).await;
    for locator in [
        b"/warehouse-other/child".as_slice(),
        b"/warehouse/../outside",
        b"/warehouse//child",
    ] {
        let mut invalid = child.clone();
        invalid.locator = locator.to_vec();
        assert!(h.driver.source_traits(&invalid).is_err());
        let mut requested = request(3);
        requested.directory = invalid;
        assert!(
            h.driver
                .prepare(requested, h.driver.new_stop_handle(OperationId(3)))
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn b25_mixed_signed_order_in_batches_and_across_server_cursors() {
    let h = harness(vec![
        opened(),
        batch(&["报表", "数据"], 4),
        batch(&["a", "a中"], 2),
        batch(&["ab", "b"], 0),
    ]);
    let traits = h.driver.source_traits(&directory()).unwrap();
    validate_hdfs_capabilities(&traits, BrowserRelocation::RestartTraversal).unwrap();
    assert_eq!(traits.consistency.value, Some(PageConsistency::Unknown));
    let mut op = start(&h, request(1)).await;
    assert_eq!(
        collect(&mut op).await,
        ["报表", "数据", "a", "a中", "ab", "b"]
    );
    let result = op.finish(FinishReason::End).await;
    assert!(result.continuation.is_none());
    assert_eq!(
        result.settlement.facts.resources,
        ResourceSettlement::Released
    );
    let calls = h.runtime.fixture.calls.lock().unwrap();
    assert_eq!(
        calls.iter().map(|call| &call.0).collect::<Vec<_>>(),
        vec![
            &Rpc::GetFileInfo,
            &Rpc::GetListing { marker: vec![] },
            &Rpc::GetListing {
                marker: "数据".as_bytes().to_vec()
            },
            &Rpc::GetListing {
                marker: "a中".as_bytes().to_vec()
            },
        ]
    );
}

#[tokio::test]
async fn b25_one_batch_crosses_both_first_and_later_signed_byte_boundaries() {
    let names = ["报表", "数据", "a", "a中", "ab", "b"];
    assert!(
        names
            .windows(2)
            .any(|pair| pair[0].as_bytes() > pair[1].as_bytes())
    );
    let h = harness(vec![opened(), batch(&names, 0)]);
    let mut op = start(&h, request(1)).await;
    assert_eq!(collect(&mut op).await, names);
    op.finish(FinishReason::End).await;
}

#[tokio::test]
async fn batch_remainder_stays_paid_and_small_demands_never_refetch() {
    let entries = (0..4096)
        .map(|i| {
            entry(
                &format!("数据{i:04}"),
                EntryKind::RegularFileHint,
                Some(i + 1),
            )
        })
        .collect();
    let h = harness(vec![
        opened(),
        Event::Batch {
            entries,
            remaining: 0,
            delay: 0,
            bytes: 4096,
        },
    ]);
    let mut op = start(&h, request(1)).await;
    let mut rows = 0;
    while let DriverStep::Batch(batch) = op
        .next(BatchDemand {
            entries: 73,
            ..demand()
        })
        .await
    {
        assert!(batch.entries.len() <= 73);
        rows += batch.entries.len();
        if rows < 4096 {
            assert!(
                h.runtime.fixture.accounts.lock().unwrap()[0]
                    .live_resources()
                    .bytes
                    > 1024 * 1024
            );
        }
    }
    assert_eq!(rows, 4096);
    assert_eq!(h.runtime.fixture.calls.lock().unwrap().len(), 2);
    let result = op.finish(FinishReason::End).await;
    assert_eq!(result.settlement.facts.cost.entries, 4096);
    assert_eq!(result.settlement.facts.live, LiveResources::default());
}

#[tokio::test]
async fn b26_special_results_are_observations_never_empty_directories() {
    for (error, expected) in [
        (
            NnFailure::NotDirectory,
            DirectoryObservation::ReplacedByNonDirectory,
        ),
        (
            NnFailure::NotFound,
            DirectoryObservation::AbsentInAuthorizedView,
        ),
        (NnFailure::UnresolvedPath, DirectoryObservation::RefusedPath),
        (
            NnFailure::UnsupportedEntry(prisena_hdfs_nn::UnsupportedEntry::Symlink),
            DirectoryObservation::RefusedPath,
        ),
    ] {
        for directory_check in [true, false] {
            let events = if directory_check {
                vec![Event::Open(Err(error))]
            } else {
                vec![opened(), Event::Error(error)]
            };
            let h = harness(events);
            let mut op = start(&h, request(1)).await;
            let DriverStep::Batch(batch) = op.next(demand()).await else {
                panic!("directory observation");
            };
            assert!(batch.entries.is_empty());
            assert_eq!(batch.directory, expected);
            assert_eq!(batch.basis, CompletenessBasis::Unknown);
            drop(batch);
            let DriverStep::Failed(failure) = op.next(demand()).await else {
                panic!("special observation must end in its exact typed refusal");
            };
            assert_eq!(failure, nn_failure(error));
            let result = op.finish(FinishReason::Failed(failure)).await;
            assert!(
                result
                    .settlement
                    .facts
                    .enumeration
                    .unwrap()
                    .completed_basis()
                    .is_none()
            );
        }
    }
}

#[test]
fn b26_child_file_id_finding_does_not_mint_an_epoch() {
    let mut binding = directory();
    binding.expected_identity = Some(NativeObjectIdentity::Hdfs {
        file_id: NonZeroU64::new(10).unwrap(),
    });
    let epoch = binding.directory_epoch;
    let child = listing::project(&entry("child", EntryKind::Directory, Some(11))).unwrap();
    assert!(matches!(
        binding.observe_identity(child.identity),
        DirectoryObservation::IdentityChanged { .. }
    ));
    assert_eq!(binding.directory_epoch, epoch);
}

#[tokio::test]
async fn b27_reservation_precedes_slice_and_background_never_takes_last_channel() {
    let mut h = harness(vec![]);
    h.driver.binding = Arc::new(BindingBudget::for_fixture(
        binding(),
        3,
        Duration::from_millis(3),
        Duration::from_secs(1),
    ));
    h.runtime.pool.state.lock().unwrap().channels = 3; // Reader/Activation/preparation
    let mut req = request(1);
    req.scheduling_class = BrowserInterest::BackgroundCalibration;
    let stop = h.driver.new_stop_handle(req.id);
    let future = h.driver.prepare(req, stop.clone());
    tokio::pin!(future);
    assert!(
        std::future::poll_fn(|cx| std::task::Poll::Ready(future.as_mut().poll(cx).is_pending()))
            .await
    );
    h.runtime.clock.advance(30_000);
    assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 0);
    assert!(h.runtime.fixture.accounts.lock().unwrap().is_empty());
    h.runtime.pool.state.lock().unwrap().channels = 2;
    h.runtime.pool.changed.notify_waiters();
    let prepared = future.await.unwrap();
    assert_eq!(prepared.started_at, Tick(30_000));
    let prepared = prepared.into_operation().unwrap();
    assert_eq!(prepared.slice.deadline, Tick(45_000));
    assert_eq!(h.runtime.pool.state.lock().unwrap().background, 1);
    h.runtime.clock.advance(1);
    let mut second = request(2);
    second.scheduling_class = BrowserInterest::BackgroundCalibration;
    let stop2 = h.driver.new_stop_handle(second.id);
    let second = h.driver.prepare(second, stop2.clone());
    tokio::pin!(second);
    assert!(
        std::future::poll_fn(|cx| std::task::Poll::Ready(second.as_mut().poll(cx).is_pending()))
            .await
    );
    let foreground = h
        .driver
        .prepare(request(3), h.driver.new_stop_handle(OperationId(3)))
        .await
        .unwrap();
    assert_eq!(h.runtime.pool.state.lock().unwrap().channels, 4);
    stop2.request_stop(StopReason::Cancelled);
    assert_eq!(
        second.await.err().unwrap().failure.code,
        BrowserErrorCode::Cancelled
    );
    drop(foreground);
    drop(prepared);
    assert_eq!(h.runtime.pool.state.lock().unwrap().channels, 2);
}

#[tokio::test]
async fn b28_timeout_backoff_and_per_binding_acquisition_budget() {
    let h = harness(vec![]);
    h.runtime
        .fixture
        .logins
        .lock()
        .unwrap()
        .extend((0..5).map(|_| Login::Fail(AcquisitionError::Timeout)));
    let automatic = |id| PreparationRequest {
        native_retry_origin: PreparationRetryOrigin::None,
        scheduling_class: BrowserInterest::BackgroundCalibration,
        ..request(id)
    };
    for id in 1..=3 {
        let error = h
            .driver
            .prepare(automatic(id), h.driver.new_stop_handle(OperationId(id)))
            .await
            .err()
            .unwrap();
        assert_eq!(error.failure.code, BrowserErrorCode::EndpointUnavailable);
        assert_eq!(error.cost.authentications, 1);
        assert_eq!(error.cost.source_bytes, 100);
        let blocked = h
            .driver
            .prepare(
                automatic(10 + id),
                h.driver.new_stop_handle(OperationId(10 + id)),
            )
            .await
            .err()
            .unwrap();
        assert_eq!(blocked.cost.authentications, 0);
        h.runtime.clock.advance(if id < 3 { 20_000 } else { 1000 });
    }
    let limit = h
        .driver
        .prepare(automatic(20), h.driver.new_stop_handle(OperationId(20)))
        .await
        .err()
        .unwrap();
    assert_eq!(
        limit.failure.limiting_axis,
        Some(BrowserLimitReason::Authorization)
    );
    assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 3);
    assert_eq!(h.runtime.pool.state.lock().unwrap().channels, 0);
}

#[tokio::test]
async fn b28_authentication_pauses_across_new_slices_and_permission_pauses_scope() {
    for error in [
        AcquisitionError::Preauthentication,
        AcquisitionError::KeyVersion,
        AcquisitionError::PrincipalUnknown,
    ] {
        let h = harness(vec![]);
        h.runtime
            .fixture
            .logins
            .lock()
            .unwrap()
            .push_back(Login::Fail(error));
        for id in 1..=2 {
            assert_eq!(
                h.driver
                    .prepare(request(id), h.driver.new_stop_handle(OperationId(id)))
                    .await
                    .err()
                    .unwrap()
                    .failure
                    .code,
                BrowserErrorCode::Unauthorized
            );
            h.runtime.clock.advance(61_000);
        }
        assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    }
    let h = harness(vec![opened(), Event::Error(NnFailure::AccessDenied)]);
    let mut op = start(&h, request(1)).await;
    assert!(matches!(
        op.next(demand()).await,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::PermissionDenied,
            ..
        })
    ));
    op.finish(FinishReason::Failed(nn_failure(NnFailure::AccessDenied)))
        .await;
    let automatic = PreparationRequest {
        native_retry_origin: PreparationRetryOrigin::None,
        scheduling_class: BrowserInterest::BackgroundCalibration,
        ..request(2)
    };
    assert_eq!(
        h.driver
            .prepare(automatic, h.driver.new_stop_handle(OperationId(2)))
            .await
            .err()
            .unwrap()
            .failure
            .code,
        BrowserErrorCode::PermissionDenied
    );
    assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn b30_expiry_stops_dispatch_and_late_batch_cannot_complete_projection() {
    for late in [false, true] {
        let h = harness(vec![
            opened(),
            batch(&["a"], 1),
            Event::Batch {
                entries: vec![entry("b", EntryKind::RegularFileHint, Some(2))],
                remaining: 0,
                delay: 1000,
                bytes: 700,
            },
        ]);
        h.runtime
            .fixture
            .logins
            .lock()
            .unwrap()
            .push_back(Login::Ready {
                life: 1000,
                delay: 0,
            });
        let mut op = start(&h, request(1)).await;
        assert!(matches!(op.next(demand()).await, DriverStep::Batch(_)));
        if !late {
            h.runtime.clock.advance(1000);
        }
        assert!(matches!(
            op.next(demand()).await,
            DriverStep::Failed(BrowserFailure {
                code: BrowserErrorCode::Expired,
                ..
            })
        ));
        assert_eq!(
            h.runtime.fixture.calls.lock().unwrap().len(),
            if late { 3 } else { 2 }
        );
        assert!(
            h.runtime
                .fixture
                .calls
                .lock()
                .unwrap()
                .iter()
                .all(|call| call.1 == Tick(1000))
        );
        let result = op
            .finish(FinishReason::Partial {
                reason: BrowserLimitReason::Authorization,
                restart_required: true,
            })
            .await;
        let end = result.settlement.facts.enumeration.as_ref().unwrap();
        assert!(!end.legal_protocol_end);
        assert!(end.completed_basis().is_none()); // Partial; no completed traversal or absence evidence
        assert_eq!(
            result.settlement.facts.cost.late_bytes,
            if late { 700 } else { 0 }
        );
        assert!(result.continuation.is_none());
        assert_eq!(
            result.settlement.facts.resources,
            ResourceSettlement::Released
        );
        // Expiry is authorization loss, not a directory reachability fact.
        // Explicit retry acquires a fresh Generation from the same Revision.
        let prepared = h
            .driver
            .prepare(request(2), h.driver.new_stop_handle(OperationId(2)))
            .await
            .unwrap();
        assert_eq!(prepared.generation.unwrap().id, GenerationId(2));
        drop(prepared);
        assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 2);
        // The fixture's unused responses are not a second cursor authority.
        h.runtime.fixture.events.lock().unwrap().clear();
    }
}

#[tokio::test]
async fn no_marker_probe_or_scope_change_can_acquire_and_no_forged_ready_can_begin() {
    let h = harness(vec![]);
    let mut wrong = request(1);
    wrong.scope = NativeScope::KeyRange {
        after: None,
        through: None,
    };
    assert!(
        h.driver
            .prepare(wrong, h.driver.new_stop_handle(OperationId(1)))
            .await
            .is_err()
    );
    assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 0);
    let stop = h.driver.new_stop_handle(OperationId(2));
    let prepared = h
        .driver
        .prepare(request(2), stop.clone())
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    let raw = RawKey {
        name: RawName::new(b"a".to_vec(), 255).unwrap(),
        comparator: BrowserComparator::JavaSignedBytes,
        facet: BrowserFacet::Name,
    };
    assert!(
        h.driver
            .begin(
                prepared,
                NamespaceWork::Enumerate(EnumerationStart::StartAfter(raw)),
                stop,
                h.authority.clone()
            )
            .is_err()
    );
    assert_eq!(h.runtime.pool.state.lock().unwrap().channels, 0);
    let stop = h.driver.new_stop_handle(OperationId(3));
    let mut prepared = h
        .driver
        .prepare(request(3), stop.clone())
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    prepared.slice.deadline.0 += 1;
    assert!(
        h.driver
            .begin(
                prepared,
                NamespaceWork::Enumerate(EnumerationStart::Beginning),
                stop,
                h.authority.clone()
            )
            .is_err()
    );
    assert!(h.runtime.fixture.calls.lock().unwrap().is_empty());
}

#[test]
fn d3_pending_values_are_not_defaults_or_unlimited_acquisition() {
    let policy = BrowserPolicy::pending_d8(PolicyEpoch(1));
    let budget = BindingBudget::from_browser(binding(), &policy);
    assert_eq!(
        budget
            .admit(Tick(0), BrowserInterest::BackgroundCalibration)
            .unwrap_err()
            .limiting_axis,
        Some(BrowserLimitReason::Authorization)
    );
}

#[tokio::test]
async fn late_hard_authentication_failure_still_pauses_binding() {
    let h = harness(vec![]);
    h.runtime
        .fixture
        .logins
        .lock()
        .unwrap()
        .push_back(Login::LateFailure(AcquisitionError::Preauthentication));
    let error = h
        .driver
        .prepare(request(1), h.driver.new_stop_handle(OperationId(1)))
        .await
        .err()
        .unwrap();
    assert_eq!(error.failure.code, BrowserErrorCode::OperationExpired);
    let error = h
        .driver
        .prepare(request(2), h.driver.new_stop_handle(OperationId(2)))
        .await
        .err()
        .unwrap();
    assert_eq!(error.failure.code, BrowserErrorCode::Unauthorized);
    assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn preparation_time_is_charged_without_shortening_connect_to_kdc_start() {
    let h = harness(vec![opened(), batch(&["a"], 0)]);
    h.runtime
        .fixture
        .logins
        .lock()
        .unwrap()
        .push_back(Login::Ready {
            life: 60_000,
            delay: 6000,
        });
    let stop = h.driver.new_stop_handle(OperationId(1));
    let prepared = h
        .driver
        .prepare(request(1), stop.clone())
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    assert_eq!(prepared.slice.deadline, Tick(15_000));
    let mut op = h
        .driver
        .begin(
            prepared,
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            h.authority.clone(),
        )
        .unwrap();
    assert_eq!(collect(&mut op).await, ["a"]);
    op.finish(FinishReason::End).await;
}

#[tokio::test]
async fn b27_pending_foreground_has_priority_across_windows() {
    let h = harness(vec![]);
    h.runtime.pool.state.lock().unwrap().priority_waiters = 1;
    let mut background = request(1);
    background.scheduling_class = BrowserInterest::BackgroundCalibration;
    let stop = h.driver.new_stop_handle(background.id);
    let waiting = h.driver.prepare(background, stop);
    tokio::pin!(waiting);
    assert!(
        std::future::poll_fn(|cx| std::task::Poll::Ready(waiting.as_mut().poll(cx).is_pending()))
            .await
    );
    let mut other_directory = directory();
    other_directory.owner.window = OwnerId(2);
    other_directory.directory_epoch = DirectoryBindingEpoch::after(1).unwrap();
    let other = HdfsDriver::new(
        Arc::clone(&h.runtime),
        Arc::clone(&h.driver.binding),
        other_directory.clone(),
        CapabilityEpoch(1),
        PolicyEpoch(1),
    );
    let mut foreground = request(2);
    foreground.directory = other_directory.clone();
    foreground.owner = other_directory.owner;
    let ready = other
        .prepare(foreground, other.new_stop_handle(OperationId(2)))
        .await
        .unwrap();
    assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    h.runtime.pool.state.lock().unwrap().priority_waiters = 0;
    h.runtime.pool.changed.notify_waiters();
    drop(waiting.await.unwrap());
    drop(ready);
    assert_eq!(h.runtime.pool.state.lock().unwrap().channels, 0);
}

#[tokio::test]
async fn cleanup_allowance_and_same_stop_are_frozen_in_ready_grant() {
    for change in 0..6 {
        let h = harness(vec![]);
        let stop = h.driver.new_stop_handle(OperationId(1));
        let mut prepared = h
            .driver
            .prepare(request(1), stop.clone())
            .await
            .unwrap()
            .into_operation()
            .unwrap();
        let mut begin_stop = stop;
        match change {
            0 => prepared.slice.cleanup.calls += 1,
            1 => prepared.slice.cleanup.bytes += 1,
            2 => prepared.slice.cleanup.tasks += 1,
            3 => prepared.slice.cleanup.deadline.0 += 1,
            4 => prepared.preparation_cost.authentications += 1,
            _ => begin_stop = h.driver.new_stop_handle(OperationId(1)),
        }
        assert!(
            h.driver
                .begin(
                    prepared,
                    NamespaceWork::Enumerate(EnumerationStart::Beginning),
                    begin_stop,
                    h.authority.clone()
                )
                .is_err()
        );
        assert_eq!(h.runtime.pool.state.lock().unwrap().channels, 0);
        assert!(h.runtime.fixture.calls.lock().unwrap().is_empty());
    }
}

struct Outstanding(Arc<AtomicBool>);
impl Drop for Outstanding {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}
impl RetainedOwnership for Outstanding {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            tasks: 1,
            ..LiveResources::default()
        }
    }
}

#[tokio::test]
async fn finish_preserves_authority_owner_and_delivered_page_payments() {
    let h = harness(vec![opened(), batch(&["a"], 0)]);
    let mut op = start(&h, request(1)).await;
    let DriverStep::Batch(page) = op.next(demand()).await else {
        panic!("page");
    };
    let live_page = page.ownership.live_resources().bytes;
    assert!(
        live_page
            >= (std::mem::size_of::<NativeBatch>() + std::mem::size_of::<NativeEntry>() + 2) as u64
    );
    assert!(matches!(op.next(demand()).await, DriverStep::End(_)));
    let dropped = Arc::new(AtomicBool::new(false));
    *h.authority.retained.lock().unwrap() = Some(Box::new(Outstanding(Arc::clone(&dropped))));
    let mut result = op.finish(FinishReason::End).await;
    result.settlement = h.authority.settle_operation(
        result.settlement.operation,
        result.settlement.facts,
        result.settlement.remaining,
    );
    assert!(!dropped.load(Ordering::SeqCst));
    assert_eq!(
        result.settlement.facts.resources,
        ResourceSettlement::Quarantined
    );
    assert_eq!(
        result
            .settlement
            .remaining
            .as_ref()
            .unwrap()
            .live_resources()
            .bytes,
        live_page
    );
    drop(page);
    assert_eq!(
        result
            .settlement
            .remaining
            .as_ref()
            .unwrap()
            .live_resources()
            .bytes,
        0
    );
    drop(result);
    assert!(dropped.load(Ordering::SeqCst));
}

#[tokio::test]
async fn caps_refuse_before_additional_dispatch_and_limited_pass_does_not_restart() {
    for axis in [
        BrowserLimitReason::Requests,
        BrowserLimitReason::Entries,
        BrowserLimitReason::Bytes,
    ] {
        let h = harness(vec![opened(), batch(&["a"], 1), batch(&["b"], 0)]);
        let mut req = request(1);
        match axis {
            BrowserLimitReason::Requests => req.limits.batches = 1,
            BrowserLimitReason::Entries => req.limits.entries = 1,
            _ => req.limits.source_bytes = 300,
        }
        let mut op = start(&h, req).await;
        assert!(matches!(op.next(demand()).await, DriverStep::Batch(_)));
        let DriverStep::Failed(error) = op.next(demand()).await else {
            panic!("bounded failure");
        };
        assert_eq!(error.limiting_axis, Some(axis));
        op.finish(FinishReason::Failed(error)).await;
        assert!(
            h.driver
                .prepare(request(2), h.driver.new_stop_handle(OperationId(2)))
                .await
                .is_err()
        );
        assert_eq!(h.runtime.fixture.calls.lock().unwrap().len(), 2);
    }
    let mut limits = request(1).limits;
    limits.wall = Duration::from_secs(60);
    limits.batches = 1000;
    limits.physical_attempts = 1000;
    limits.source_bytes = u64::MAX;
    clamp_limits(&mut limits);
    assert_eq!(
        (
            limits.wall,
            limits.batches,
            limits.physical_attempts,
            limits.source_bytes
        ),
        (Duration::from_secs(15), 64, 192, 64 * 1024 * 1024)
    );
}

#[tokio::test]
async fn repeated_or_reversed_names_and_oversized_batch_fail_without_end() {
    for names in [vec!["a", "a"], vec!["ab", "a中"], vec!["a"; 4097]] {
        let h = harness(vec![opened(), batch(&names, 0)]);
        let mut op = start(&h, request(1)).await;
        let DriverStep::Failed(error) = op.next(demand()).await else {
            panic!("refused batch");
        };
        let result = op.finish(FinishReason::Failed(error)).await;
        assert!(
            result
                .settlement
                .facts
                .enumeration
                .unwrap()
                .completed_basis()
                .is_none()
        );
        assert_eq!(
            result.settlement.facts.resources,
            ResourceSettlement::Released
        );
    }
}

#[tokio::test]
async fn successful_explicit_requalification_restores_scheduling_without_a_cursor() {
    let h = harness(vec![opened(), batch(&["a"], 1), opened(), batch(&["b"], 0)]);
    let mut limited_request = request(1);
    limited_request.limits.batches = 1;
    let mut op = start(&h, limited_request).await;
    assert!(matches!(op.next(demand()).await, DriverStep::Batch(_)));
    let DriverStep::Failed(error) = op.next(demand()).await else {
        panic!("limit");
    };
    op.finish(FinishReason::Failed(error)).await;
    assert!(
        h.driver
            .prepare(request(2), h.driver.new_stop_handle(OperationId(2)))
            .await
            .is_err()
    );
    let mut requalify = request(3);
    requalify.purpose = OperationPurpose::RequalifyLimitedScope;
    let mut op = start(&h, requalify).await;
    assert_eq!(collect(&mut op).await, ["b"]);
    op.finish(FinishReason::End).await;
    let prepared = h
        .driver
        .prepare(request(4), h.driver.new_stop_handle(OperationId(4)))
        .await
        .unwrap();
    drop(prepared);
    assert!(
        h.runtime
            .fixture
            .calls
            .lock()
            .unwrap()
            .iter()
            .all(|(rpc, _)| match rpc {
                Rpc::GetFileInfo => true,
                Rpc::GetListing { marker, .. } => marker.is_empty(),
            })
    );
}

#[tokio::test]
async fn stopped_operation_releases_remainder_without_new_dispatch() {
    let h = harness(vec![opened(), batch(&["a"], 1)]);
    let mut op = start(&h, request(1)).await;
    assert!(matches!(op.next(demand()).await, DriverStep::Batch(_)));
    op.stop_handle().request_stop(StopReason::OwnerReleased);
    assert!(matches!(op.next(demand()).await, DriverStep::Stopped));
    let result = op
        .finish(FinishReason::Stopped(StopReason::OwnerReleased))
        .await;
    assert_eq!(
        result.settlement.facts.resources,
        ResourceSettlement::Released
    );
    assert_eq!(h.runtime.fixture.calls.lock().unwrap().len(), 2);
    assert!(result.continuation.is_none());
}

impl BrowserClock for Authority {
    fn now(&self) -> Tick {
        self.clock.tick()
    }
}

impl BrowserClock for MockRuntime {
    fn now(&self) -> Tick {
        self.clock.tick()
    }
}

#[tokio::test]
async fn hdfs_ready_rejection_control_refusal_precedes_any_acquisition() {
    let h = harness(vec![]);
    h.runtime
        .fixture
        .refuse_control
        .store(true, Ordering::SeqCst);
    let req = request(1);
    let error = h
        .driver
        .prepare(req.clone(), h.driver.new_stop_handle(req.id))
        .await
        .err()
        .expect("the original control quote is refused");
    assert_eq!(
        error.failure.limiting_axis,
        Some(BrowserLimitReason::ResourceCapacity)
    );
    assert!(error.retained.is_none());
    assert_eq!(error.cost.authentications, 0);
    assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 0);
    assert!(h.runtime.fixture.calls.lock().unwrap().is_empty());
    assert_eq!(h.runtime.pool.state.lock().unwrap().channels, 0);
    for account in h.runtime.fixture.accounts.lock().unwrap().iter() {
        assert_eq!(account.live_resources(), LiveResources::default());
    }
}

#[tokio::test]
async fn hdfs_ready_rejection_releases_idle_owners_without_quarantine() {
    let h = harness(vec![]);
    let req = request(1);
    let ready = h
        .driver
        .prepare(req.clone(), h.driver.new_stop_handle(req.id))
        .await
        .unwrap();
    let account = h.runtime.fixture.accounts.lock().unwrap()[0].clone();
    assert!(account.live_resources().bytes > 0);
    let error = ready
        .into_operation()
        .unwrap()
        .reject(failure(BrowserErrorCode::Revoked));
    assert!(
        error.retained.is_none(),
        "a synchronous close cannot fabricate unfinished work"
    );
    assert_eq!(h.runtime.pool.state.lock().unwrap().channels, 0);
    assert_eq!(h.runtime.fixture.retired.load(Ordering::SeqCst), 1);
    assert_eq!(account.live_resources(), LiveResources::default());
}

#[test]
fn native_retry_origin_only_admits_its_exact_foreground_initial_combination() {
    let h = harness(vec![]);
    h.driver.state.lock().unwrap().limited = Some(limited(BrowserLimitReason::Entries));
    for (origin, purpose, class, admitted) in [
        (
            PreparationRetryOrigin::None,
            OperationPurpose::InitialEnumeration,
            BrowserInterest::ForegroundDirect,
            false,
        ),
        (
            PreparationRetryOrigin::None,
            OperationPurpose::InitialEnumeration,
            BrowserInterest::VisibleDirectory,
            false,
        ),
        (
            PreparationRetryOrigin::None,
            OperationPurpose::InitialEnumeration,
            BrowserInterest::BackgroundCalibration,
            false,
        ),
        (
            PreparationRetryOrigin::NativeExplicitRetry,
            OperationPurpose::InitialEnumeration,
            BrowserInterest::ForegroundDirect,
            true,
        ),
        (
            PreparationRetryOrigin::NativeExplicitRetry,
            OperationPurpose::InitialEnumeration,
            BrowserInterest::VisibleDirectory,
            false,
        ),
        (
            PreparationRetryOrigin::NativeExplicitRetry,
            OperationPurpose::InitialEnumeration,
            BrowserInterest::BackgroundCalibration,
            false,
        ),
        (
            PreparationRetryOrigin::NativeExplicitRetry,
            OperationPurpose::Reconcile,
            BrowserInterest::ForegroundDirect,
            false,
        ),
        (
            PreparationRetryOrigin::NativeExplicitRetry,
            OperationPurpose::RequalifyLimitedScope,
            BrowserInterest::ForegroundDirect,
            false,
        ),
        (
            PreparationRetryOrigin::None,
            OperationPurpose::RequalifyLimitedScope,
            BrowserInterest::ForegroundDirect,
            true,
        ),
    ] {
        let mut request = request(1);
        request.native_retry_origin = origin;
        request.purpose = purpose;
        request.scheduling_class = class;
        let result = h
            .driver
            .preflight(&request, &h.driver.new_stop_handle(request.id));
        assert_eq!(
            result.is_ok(),
            admitted,
            "{origin:?}/{purpose:?}/{class:?}: {result:?}"
        );
        assert_eq!(
            h.driver
                .state
                .lock()
                .unwrap()
                .limited
                .as_ref()
                .unwrap()
                .limiting_axis,
            Some(BrowserLimitReason::Entries)
        );
    }
    assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 0);
    assert!(h.runtime.fixture.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn explicit_retry_without_original_native_budget_keeps_authentication_veto() {
    use crate::workspace_browser::browser::{Command, RootRegistration, StorageBrowser};

    let h = harness(vec![]);
    let runtime = h.runtime.clone();
    runtime
        .fixture
        .logins
        .lock()
        .unwrap()
        .push_back(Login::Fail(AcquisitionError::Preauthentication));
    let original = directory();
    let mut browser = StorageBrowser::new(
        Arc::new(h.driver),
        runtime.clone(),
        BrowserPolicy::proposed_v1(PolicyEpoch(1)),
    )
    .unwrap();
    browser.register_owner(original.owner.clone()).unwrap();
    browser
        .register_root(RootRegistration {
            window: original.owner.window,
            root: original.root.clone(),
            mount_epoch: original.mount_epoch,
            locator: original.locator,
            binding: Some(binding()),
            acquisition: BrowserLeaseAcquisition::FreshPerOperation,
            calibration: BrowserCalibrationMode::ExplicitAndManualOnly,
            activated: true,
        })
        .unwrap();
    let observe = |sequence, existing, freshness| {
        Command::Observe(Box::new(BrowserObserveRequest {
            request_sequence: sequence,
            existing,
            root: original.root.clone(),
            directory: if sequence == 1 {
                BrowserDirectoryRef::Root
            } else {
                BrowserDirectoryRef::ExistingObservation
            },
            interest: BrowserInterest::ForegroundDirect,
            activation: BrowserActivationIntent::PreserveActivation,
            query: BrowserQuery {
                sort: BrowserSort::SourceOrder,
                name_filter: None,
            },
            freshness,
            window_rows: 10,
            pins: BrowserPins {
                focus: None,
                selected: vec![],
                expanded: vec![],
                range: None,
            },
        }))
    };
    let receipt = browser.command(
        &original.owner,
        observe(1, None, BrowserFreshnessDemand::Reconcile),
    );
    let BrowserCommandReceipt::Sequenced {
        outcome: BrowserReceiptOutcome::Observed { view },
        ..
    } = receipt
    else {
        panic!("original manual Root observation");
    };
    for _ in 0..100 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    assert_eq!(runtime.fixture.accounts.lock().unwrap().len(), 1);
    assert!(
        browser
            .view(&original.owner, &view)
            .unwrap()
            .1
            .pass
            .is_none()
    );
    browser.command(
        &original.owner,
        observe(2, Some(view.clone()), BrowserFreshnessDemand::ExplicitRetry),
    );
    assert!(
        browser
            .view(&original.owner, &view)
            .unwrap()
            .1
            .pass
            .is_none(),
        "without its original native budget, the retry cannot queue a new Pass"
    );
    for _ in 0..100 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    assert_eq!(
        runtime.fixture.accounts.lock().unwrap().len(),
        1,
        "the original main fixture records no second preparation reservation"
    );
    assert_eq!(runtime.pool.state.lock().unwrap().channels, 0);
    assert!(runtime.fixture.calls.lock().unwrap().is_empty());
}
