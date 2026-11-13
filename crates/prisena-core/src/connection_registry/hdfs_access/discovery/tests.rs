//! HD-5 actor design tests. The KDC is the deterministic fictitious-key peer;
//! the NN adapter is a test double, never a claim of protocol/native acceptance.
use super::*;
use crate::connection_registry::hdfs_access::tests::{
    Fixture, Gate, TEST_LOCK, assert_retired, peer,
};
use crate::workspace_browser::contract::*;
use crate::workspace_browser::driver::hdfs::{
    DiscoveryAccount, NameNode, RetiringNameNode, Runtime,
    runtime::{self, DiscoveryAuthority, NativeRuntime},
};
use crate::workspace_browser::wire::*;
use prisena_hdfs_contract::HdfsAbsolutePath;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Waker};
mod command_loop;
mod fixture;
mod ready_rejection;
mod round_two;

struct Registry {
    authority: Mutex<ConnectionAuthority>,
    backend: Arc<TestBackend>,
    begins: AtomicUsize,
    queries: AtomicUsize,
    last_account: Mutex<Option<ledger::OperationAccount>>,
    backends: Mutex<Vec<Arc<TestBackend>>>,
}
impl DiscoveryAuthority for Registry {
    fn budget(
        &self,
        binding: &BindingRevision,
        kind: HdfsAcquisitionKind,
    ) -> Result<HdfsKdcBudgetSnapshot> {
        self.queries.fetch_add(1, Ordering::SeqCst);
        self.authority
            .lock()
            .unwrap()
            .hdfs_kdc_budget(&binding.connection, &binding.revision, kind)
    }
    fn validate_configuration(&self, binding: &BindingRevision) -> Result<()> {
        self.authority
            .lock()
            .unwrap()
            .validate_hdfs_discovery_configuration(
                &binding.connection,
                &binding.revision,
                &binding.binding,
            )
    }
    fn reserve_acquisition(
        &self,
        binding: &BindingRevision,
        kind: HdfsAcquisitionKind,
        deadline: Instant,
    ) -> Result<Option<HdfsAcquisitionAdmission>> {
        self.authority
            .lock()
            .unwrap()
            .reserve_hdfs_acquisition(&binding.connection, &binding.revision, kind, deadline)
            .map(Some)
    }
    fn begin(
        &self,
        binding: &BindingRevision,
        kind: HdfsAcquisitionKind,
        account: ledger::OperationAccount,
        admission: Option<HdfsAcquisitionAdmission>,
    ) -> Result<HdfsDiscoveryBegin> {
        let ordinal = self.begins.fetch_add(1, Ordering::SeqCst);
        *self.last_account.lock().unwrap() = Some(account.clone());
        let mut operation = self.authority.lock().unwrap().begin_hdfs_discovery(
            &binding.connection,
            &binding.revision,
            &binding.binding,
            kind,
            account.clone(),
            admission,
        )?;
        let backend = if ordinal == 0 {
            self.backend.clone()
        } else {
            Arc::new(TestBackend {
                io: peer::Peer::new("alice"),
                gate: Gate::default(),
                stage: usize::MAX,
                reached: AtomicUsize::new(0),
                calls: AtomicUsize::new(0),
                failure: NnFailure::NotDirectory,
                retire_hold: AtomicBool::new(false),
                retire_gate: Gate::default(),
                listing: None,
            })
        };
        self.backends.lock().unwrap().push(backend.clone());
        operation.discovery_backend = Some(backend);
        HdfsDiscoveryBegin::new(async move { Ok(operation) }, &account)
    }
}
fn poll<F: Future>(future: Pin<&mut F>) -> std::task::Poll<F::Output> {
    future.poll(&mut Context::from_waker(Waker::noop()))
}
fn binding(fixture: &Fixture) -> BindingRevision {
    let connection = fixture.authority.require_connection("alice").unwrap();
    BindingRevision {
        connection: connection.connection_id.clone(),
        revision: connection.connection_revision.clone(),
        binding: connection.credential_binding.binding_id.clone(),
        endpoint: "nn".into(),
        trust_epoch: 1,
    }
}
fn setup(
    host: &supervisor::process::HdfsHostRuntime,
    fixture: Fixture,
    stage: usize,
    case: peer::Case,
) -> (NativeRuntime, Arc<Registry>, PreparationRequest) {
    setup_failure(host, fixture, stage, case, NnFailure::NotDirectory)
}
fn setup_failure(
    host: &supervisor::process::HdfsHostRuntime,
    fixture: Fixture,
    stage: usize,
    case: peer::Case,
    failure: NnFailure,
) -> (NativeRuntime, Arc<Registry>, PreparationRequest) {
    let request = runtime::tests::request(binding(&fixture));
    let mut io = peer::Peer::new("alice");
    io.case = case;
    io.hold_at = if stage == 1 || stage == 2 { stage } else { 0 };
    let registry = Arc::new(Registry {
        authority: Mutex::new(fixture.authority),
        backend: Arc::new(TestBackend {
            io,
            gate: Gate::default(),
            stage,
            reached: AtomicUsize::new(0),
            calls: AtomicUsize::new(0),
            failure,
            retire_hold: AtomicBool::new(false),
            retire_gate: Gate::default(),
            listing: None,
        }),
        begins: AtomicUsize::new(0),
        queries: AtomicUsize::new(0),
        last_account: Mutex::new(None),
        backends: Mutex::new(Vec::new()),
    });
    let runtime = NativeRuntime::new(
        runtime::tests::clock(),
        registry.clone(),
        request.binding.clone().unwrap(),
        request.directory.clone(),
        prisena_hdfs_nn::ScopeId {
            root_generation: 1,
            authorization_nonce: [1; 16],
        },
        host,
    )
    .unwrap();
    (runtime, registry, request)
}

fn native_driver(
    runtime: Arc<NativeRuntime>,
    request: &PreparationRequest,
) -> crate::workspace_browser::driver::hdfs::HdfsDriver<NativeRuntime> {
    crate::workspace_browser::driver::hdfs::HdfsDriver::new(
        runtime,
        Arc::new(
            crate::workspace_browser::driver::hdfs::BindingBudget::from_browser(
                request.binding.clone().unwrap(),
                &BrowserPolicy::pending_d8(PolicyEpoch(1)),
            ),
        ),
        request.directory.clone(),
        CapabilityEpoch(1),
        PolicyEpoch(1),
    )
}

#[test]
fn hdfs_repair_driver_failed_acquisition_owner_eventually_releases() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let fixture = Fixture::new();
        fixture.vault.hold.store(true, Ordering::Release);
        let vault = Arc::clone(&fixture.vault);
        let (runtime, registry, request) = setup(&host, fixture, 0, peer::Case::Normal);
        let runtime = Arc::new(runtime);
        let driver = native_driver(runtime.clone(), &request);
        let stop = driver.new_stop_handle(request.id);
        let mut preparing = Box::pin(driver.prepare(request.clone(), stop.clone()));
        assert!(poll(preparing.as_mut()).is_pending());
        tokio::task::yield_now().await;
        stop.request_stop(StopReason::Cancelled);
        let failed = preparing.await.err().unwrap();
        let owner = failed.retained.unwrap();
        let original = registry.last_account.lock().unwrap().take().unwrap();
        vault.gate.release();
        for _ in 0..20 {
            if owner.live_resources() == LiveResources::default() {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert_eq!(
            owner.live_resources(),
            LiveResources::default(),
            "the Driver's returned owner must release without manually dropping its account"
        );
        drop(owner);
        assert_retired(&original);
    })
    .unwrap();
}

#[test]
fn hdfs_repair_concurrent_first_slices_wait_before_vault() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let fixture = Fixture::new();
        fixture.vault.hold.store(true, Ordering::Release);
        let vault = Arc::clone(&fixture.vault);
        let (runtime, _, request) = setup(&host, fixture, 0, peer::Case::Normal);
        let runtime = Arc::new(runtime);
        let driver = native_driver(runtime.clone(), &request);
        let mut second = request.clone();
        second.id = OperationId(2);
        second.pass = PassId(2);
        let mut first =
            Box::pin(driver.prepare(request.clone(), driver.new_stop_handle(request.id)));
        let later_stop = driver.new_stop_handle(second.id);
        let mut later = Box::pin(driver.prepare(second.clone(), later_stop.clone()));
        assert!(poll(first.as_mut()).is_pending());
        tokio::task::yield_now().await;
        assert!(poll(later.as_mut()).is_pending());
        tokio::task::yield_now().await;
        let reads_before_settlement = vault.reads.load(Ordering::SeqCst);
        later_stop.request_stop(StopReason::Cancelled);
        let b = later.await;
        vault.gate.release();
        let a = first.await;
        assert!(
            a.is_ok() && b.is_err(),
            "the first completes and the waiting caller cancels"
        );
        drop((a, b));
        for _ in 0..5 {
            tokio::task::yield_now().await;
            runtime
                .hdfs_kdc_budget(BrowserInterest::ForegroundDirect)
                .unwrap();
        }
        assert_eq!(
            reads_before_settlement, 1,
            "unproven concurrent Slices must not read the vault together"
        );
    })
    .unwrap();
}

#[test]
fn hdfs_repair_driver_observation_owner_retires_through_scheduler() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    use crate::workspace_browser::{
        policy::Policy,
        scheduler::{Account, Scheduler},
    };
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let (runtime, registry, request) =
            setup(&host, Fixture::new(), usize::MAX, peer::Case::Normal);
        let runtime = Arc::new(runtime);
        runtime
            .hdfs_kdc_budget(BrowserInterest::ForegroundDirect)
            .unwrap();
        let baseline = ledger::HdfsAggregate::global().snapshot().live;
        let driver = native_driver(runtime.clone(), &request);
        let stop = driver.new_stop_handle(request.id);
        let prepared = driver
            .prepare(request.clone(), stop.clone())
            .await
            .unwrap_or_else(|e| panic!("prepare: {:?}", e.failure.code));
        let original = registry.last_account.lock().unwrap().take().unwrap();
        let authority = runtime::test_authority::TestAuthority::new(runtime.clone());
        let mut op = driver
            .begin(
                prepared.into_operation().unwrap(),
                NamespaceWork::Enumerate(EnumerationStart::Beginning),
                stop,
                authority,
            )
            .unwrap_or_else(|e| panic!("begin: {:?}", e.failure.code));
        let batch = match op
            .next(BatchDemand {
                entries: 500,
                retained_bytes: 1024 * 1024,
                backpressure_budget: Duration::from_secs(1),
            })
            .await
        {
            DriverStep::Batch(batch) => batch,
            _ => panic!("expected terminal directory observation"),
        };
        assert_eq!(
            batch.directory,
            DirectoryObservation::ReplacedByNonDirectory
        );
        let settlement = op.finish(FinishReason::End).await.settlement;
        let owner = settlement.remaining.expect("retained projection owner");
        let scheduler = Scheduler::new(
            Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap(),
            runtime.now(),
        );
        let payment = scheduler
            .reserve(
                Account::directory(&request.directory, request.binding.as_ref(), request.pass),
                LiveResources {
                    permits: 1,
                    ..LiveResources::default()
                },
            )
            .unwrap();
        scheduler.retain_until_released(payment, owner, settlement.facts.resources);
        assert_eq!(scheduler.retired_count(), 1);
        drop(batch);
        scheduler.collect_retired();
        assert_eq!(scheduler.retired_count(), 0);
        assert_retired(&original);
        drop(original);
        let after = ledger::HdfsAggregate::global().snapshot().live;
        // Other tests may construct/drop only their process runtime controller
        // outside TEST_LOCK; original per-operation bytes were checked above.
        assert_eq!(
            (after.retained_bytes, after.nn_channels, after.tasks),
            (
                baseline.retained_bytes,
                baseline.nn_channels,
                baseline.tasks
            )
        );
    })
    .unwrap();
}

#[test]
fn hdfs_repair_first_settlement_wakes_success_and_auth_pause_waiters() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        for denied in [false, true] {
            let fixture = Fixture::new();
            let vault = fixture.vault.clone();
            let (runtime, registry, request) = setup(
                &host,
                fixture,
                1,
                if denied {
                    peer::Case::Error(24)
                } else {
                    peer::Case::Normal
                },
            );
            let runtime = Arc::new(runtime);
            let driver = native_driver(runtime.clone(), &request);
            let mut second = request.clone();
            second.id = OperationId(2);
            second.pass = PassId(2);
            second.reservation_deadline = Tick(15_000);
            let mut first =
                Box::pin(driver.prepare(request.clone(), driver.new_stop_handle(request.id)));
            assert!(poll(first.as_mut()).is_pending());
            tokio::task::yield_now().await;
            assert_eq!(registry.backend.io.calls.load(Ordering::SeqCst), 1);
            let mut later =
                Box::pin(driver.prepare(second.clone(), driver.new_stop_handle(second.id)));
            assert!(poll(later.as_mut()).is_pending());
            tokio::task::yield_now().await;
            assert_eq!(vault.reads.load(Ordering::SeqCst), 1);
            registry.backend.io.gate.release();
            let (a, b) =
                tokio::time::timeout(Duration::from_secs(1), async { tokio::join!(first, later) })
                    .await
                    .expect("settlement must wake before retry_at");
            if denied {
                assert_eq!(
                    a.as_ref().err().unwrap().failure.code,
                    BrowserErrorCode::Unauthorized
                );
                let refused = b.as_ref().err().unwrap();
                assert_eq!(refused.failure.code, BrowserErrorCode::Unauthorized);
                assert_eq!(refused.cost.authentications, 0);
                assert_eq!(vault.reads.load(Ordering::SeqCst), 1);
            } else {
                assert!(a.is_ok() && b.is_ok());
                assert_eq!(vault.reads.load(Ordering::SeqCst), 2);
            }
            drop((a, b));
            for _ in 0..5 {
                tokio::task::yield_now().await;
                runtime
                    .hdfs_kdc_budget(BrowserInterest::ForegroundDirect)
                    .unwrap();
            }
            let calls: usize = registry
                .backends
                .lock()
                .unwrap()
                .iter()
                .map(|backend| backend.io.calls.load(Ordering::SeqCst))
                .sum();
            assert_eq!(calls, if denied { 1 } else { 4 });
        }
    })
    .unwrap();
}

#[test]
fn hdfs_repair_unproven_waiter_expires_at_its_own_reservation_deadline() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let fixture = Fixture::new();
        let vault = fixture.vault.clone();
        let (runtime, registry, request) = setup(&host, fixture, 1, peer::Case::Normal);
        let runtime = Arc::new(runtime);
        let driver = native_driver(runtime.clone(), &request);
        let stop = driver.new_stop_handle(request.id);
        let mut first = Box::pin(driver.prepare(request.clone(), stop.clone()));
        assert!(poll(first.as_mut()).is_pending());
        tokio::task::yield_now().await;
        let mut second = request.clone();
        second.id = OperationId(2);
        second.pass = PassId(2);
        second.reservation_deadline = Tick(runtime.now().0 + 10);
        let refused = driver
            .prepare(second.clone(), driver.new_stop_handle(second.id))
            .await
            .err()
            .unwrap();
        assert_eq!(refused.failure.code, BrowserErrorCode::Limit);
        assert_eq!(
            refused.failure.limiting_axis,
            Some(BrowserLimitReason::Deadline)
        );
        assert_eq!(vault.reads.load(Ordering::SeqCst), 1);
        assert_eq!(registry.backend.io.calls.load(Ordering::SeqCst), 1);
        stop.request_stop(StopReason::Cancelled);
        drop(first.await);
        registry.backend.io.gate.release();
        for _ in 0..5 {
            tokio::task::yield_now().await;
            runtime
                .hdfs_kdc_budget(BrowserInterest::ForegroundDirect)
                .unwrap();
        }
    })
    .unwrap();
}

#[test]
fn hdfs_repair_check_queues_at_priority_before_vault_or_kdc() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    use ledger::NnChannelClass;
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let mut fixture = Fixture::new();
        let vault = fixture.vault.clone();
        let mut operation = fixture.operation("alice");
        let original = operation.account();
        let aggregate = ledger::HdfsAggregate::global();
        let until = Instant::now() + Duration::from_secs(10);
        let mut held = Vec::new();
        for _ in 0..4 {
            held.push(
                aggregate
                    .reserve_nn_channel(NnChannelClass::Foreground, until)
                    .await
                    .unwrap(),
            );
        }
        let io = peer::Peer::new("alice");
        let nn = super::super::tests::TestNameNode::default();
        let mut check = Box::pin(operation.run_with(&io, &nn));
        assert!(poll(check.as_mut()).is_pending());
        assert_eq!(vault.reads.load(Ordering::SeqCst), 0);
        assert_eq!(io.calls.load(Ordering::SeqCst), 0);
        let mut foreground =
            Box::pin(aggregate.reserve_nn_channel(NnChannelClass::Foreground, until));
        assert!(poll(foreground.as_mut()).is_pending());
        drop(held.pop());
        assert!(poll(foreground.as_mut()).is_pending());
        drop(check.await.unwrap());
        assert_eq!(nn.calls.load(Ordering::SeqCst), 1);
        drop(foreground.await.unwrap());
        drop(held);
        operation.drain().await;
        drop(operation);
        assert_retired(&original);
    })
    .unwrap();
}

#[test]
fn hdfs_repair_actor_completion_releases_channel_without_reap_and_vault_cannot_pin_it() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        for vault_stuck in [false, true] {
            let fixture = Fixture::new();
            let vault = fixture.vault.clone();
            vault.hold.store(vault_stuck, Ordering::Release);
            let (runtime, registry, mut request) = setup(
                &host,
                fixture,
                if vault_stuck { 0 } else { usize::MAX },
                peer::Case::Normal,
            );
            if vault_stuck {
                request.limits.wall = Duration::from_millis(30);
            }
            let stop = runtime::tests::stop();
            let reservation = runtime
                .reserve(&request, &stop)
                .await
                .unwrap_or_else(|_| panic!("reservation"));
            let original = reservation.account.original_account_for_test();
            let aggregate = ledger::HdfsAggregate::global();
            let until = Instant::now() + Duration::from_secs(2);
            let mut others = Vec::new();
            for _ in 0..3 {
                others.push(
                    aggregate
                        .reserve_nn_channel(ledger::NnChannelClass::Foreground, until)
                        .await
                        .unwrap(),
                );
            }
            if vault_stuck {
                let failed = runtime
                    .acquire(
                        &request,
                        Tick(30),
                        Duration::from_secs(5),
                        &reservation.account,
                        &stop,
                    )
                    .await
                    .err()
                    .unwrap();
                assert_eq!(
                    failed.error.browser().code,
                    BrowserErrorCode::OperationExpired
                );
                assert!(original.snapshot().live.tasks > 0);
                let available = tokio::time::timeout(
                    Duration::from_millis(200),
                    aggregate.reserve_nn_channel(ledger::NnChannelClass::Priority, until),
                )
                .await
                .unwrap()
                .unwrap();
                drop(available);
                vault.gate.release();
                drop(failed);
            } else {
                let acquired = runtime
                    .acquire(
                        &request,
                        Tick(15_000),
                        Duration::from_secs(5),
                        &reservation.account,
                        &stop,
                    )
                    .await
                    .unwrap_or_else(|_| panic!("acquire"));
                let mut waiting =
                    Box::pin(aggregate.reserve_nn_channel(ledger::NnChannelClass::Priority, until));
                assert!(poll(waiting.as_mut()).is_pending());
                drop(acquired.nn); // no close/retire/live_resources/reap call
                drop(
                    tokio::time::timeout(Duration::from_millis(200), waiting)
                        .await
                        .unwrap()
                        .unwrap(),
                );
            }
            drop(others);
            for _ in 0..5 {
                tokio::task::yield_now().await;
                runtime
                    .hdfs_kdc_budget(BrowserInterest::ForegroundDirect)
                    .unwrap();
            }
            drop((registry, runtime, reservation));
            assert_retired(&original);
        }
    })
    .unwrap();
}

#[test]
fn hdfs_repair_impossible_slices_refuse_before_begin_vault_and_kdc() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let fixture = Fixture::new();
        let vault = fixture.vault.clone();
        let (runtime, registry, base) = setup(&host, fixture, usize::MAX, peer::Case::Normal);
        for (calls, attempts, bytes, reason) in [
            (0, 192, 64 * 1024 * 1024, BrowserLimitReason::Requests),
            (64, 2, 64 * 1024 * 1024, BrowserLimitReason::Requests),
            (64, 3, 64 * 1024 * 1024, BrowserLimitReason::Requests),
            (64, 192, MIN_DISCOVERY_STREAM, BrowserLimitReason::Bytes),
        ] {
            let mut request = base.clone();
            request.limits.logical_requests = calls;
            request.limits.physical_attempts = attempts;
            request.limits.source_bytes = bytes;
            let stop = runtime::tests::stop();
            let reservation = runtime
                .reserve(&request, &stop)
                .await
                .unwrap_or_else(|_| panic!("reservation"));
            let failure = runtime
                .acquire(
                    &request,
                    Tick(15_000),
                    Duration::from_secs(5),
                    &reservation.account,
                    &stop,
                )
                .await
                .err()
                .unwrap();
            assert_eq!(failure.error.browser().limiting_axis, Some(reason));
            assert_eq!(reservation.account.cost().authentications, 0);
        }
        assert_eq!(registry.begins.load(Ordering::SeqCst), 0);
        assert_eq!(vault.reads.load(Ordering::SeqCst), 0);
        assert_eq!(registry.backend.io.calls.load(Ordering::SeqCst), 0);
        let stop = runtime::tests::stop();
        let reservation = runtime
            .reserve(&base, &stop)
            .await
            .unwrap_or_else(|_| panic!("reservation"));
        let mut invalid = base.clone();
        invalid.directory.locator = b"/outside".to_vec();
        let failure = runtime
            .acquire(
                &invalid,
                Tick(15_000),
                Duration::from_secs(5),
                &reservation.account,
                &stop,
            )
            .await
            .err()
            .unwrap();
        assert_eq!(
            failure.error.browser().code,
            BrowserErrorCode::UnsupportedPath
        );
        assert_eq!(registry.begins.load(Ordering::SeqCst), 0);
    })
    .unwrap();
}

#[test]
fn hdfs_repair_numeric_only_constructor_preserves_native_dns_cause() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let fixture = Fixture::with_nn_host(&[18088], "fictional-nn.test");
        let request = runtime::tests::request(binding(&fixture));
        let vault = fixture.vault.clone();
        let error = NativeRuntime::new(
            runtime::tests::clock(),
            Arc::new(Mutex::new(fixture.authority)),
            request.binding.unwrap(),
            request.directory,
            prisena_hdfs_nn::ScopeId {
                root_generation: 1,
                authorization_nonce: [1; 16],
            },
            &host,
        )
        .err()
        .unwrap();
        assert_eq!(error, HdfsAccessFailure::DnsNotImplemented);
        assert_eq!(
            crate::workspace_browser::driver::hdfs::AcquisitionError::Host(error)
                .browser()
                .code,
            BrowserErrorCode::UnsupportedPath
        );
        assert_eq!(vault.reads.load(Ordering::SeqCst), 0);
    })
    .unwrap();
}

#[test]
fn hdfs_repair_quarantine_reports_live_nn_socket_and_descriptor() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let (runtime, registry, request) =
            setup(&host, Fixture::new(), usize::MAX, peer::Case::Normal);
        let stop = runtime::tests::stop();
        let reservation = runtime
            .reserve(&request, &stop)
            .await
            .unwrap_or_else(|_| panic!("reservation"));
        let acquired = runtime
            .acquire(
                &request,
                Tick(15_000),
                Duration::from_secs(5),
                &reservation.account,
                &stop,
            )
            .await
            .unwrap_or_else(|_| panic!("acquire"));
        // No yield between cancel and this observation: the owned NN still exists.
        let owner = acquired.nn.close().unwrap();
        let live = owner.live_resources();
        assert_eq!(live.sockets, 1);
        assert_eq!(live.file_descriptors, 1);
        let retired = owner
            .retire(CleanupAllowance {
                tasks: 1,
                calls: 0,
                bytes: 0,
                deadline: Tick(5_000),
            })
            .await;
        assert!(retired.remaining.is_none());
        drop((registry, runtime, reservation));
    })
    .unwrap();
}

#[test]
fn hdfs_hd5_actor_cancels_vault_as_tgs_connect_and_command_and_keeps_real_quarantine() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        for stage in 0..=4 {
            let fixture = Fixture::new();
            fixture.vault.hold.store(stage == 0, Ordering::Release);
            let vault = Arc::clone(&fixture.vault);
            let (runtime, registry, request) = setup(&host, fixture, stage, peer::Case::Normal);
            let stop = runtime::tests::stop();
            let reservation = runtime
                .reserve(&request, &stop)
                .await
                .unwrap_or_else(|_| panic!("paid reservation"));
            let account = Arc::clone(&reservation.account);
            let original = account.original_account_for_test();
            let mut acquiring = Box::pin(runtime.acquire(
                &request,
                Tick(15_000),
                Duration::from_secs(5),
                &account,
                &stop,
            ));
            let closing = if stage < 4 {
                assert!(poll(acquiring.as_mut()).is_pending());
                for _ in 0..3 {
                    tokio::task::yield_now().await;
                }
                stop.request_stop(StopReason::Cancelled);
                let failure = acquiring.await.err().unwrap();
                assert_eq!(failure.error.browser().code, BrowserErrorCode::Cancelled);
                failure.retained.unwrap()
            } else {
                let mut acquired = acquiring
                    .await
                    .unwrap_or_else(|_| panic!("fictitious NN ready"));
                let path = HdfsAbsolutePath::new("/warehouse").unwrap();
                let mut opening = Box::pin(acquired.nn.open_directory(
                    &path,
                    crate::workspace_browser::driver::hdfs::Attempt {
                        deadline: Tick(15_000),
                        remaining_socket_bytes: 1024,
                        remaining_attempts: 3,
                    },
                    &stop,
                ));
                assert!(poll(opening.as_mut()).is_pending());
                tokio::task::yield_now().await;
                stop.request_stop(StopReason::Cancelled);
                assert_eq!(
                    opening.await.err().unwrap().browser().code,
                    BrowserErrorCode::Cancelled
                );
                Box::new(acquired.nn.close().unwrap()) as Box<dyn RetainedOwnership>
            };
            if stage == 0 {
                assert!(closing.live_resources().tasks > 0);
                assert!(original.snapshot().live.tasks > 0);
                vault.gate.release();
            }
            for _ in 0..10 {
                if closing.live_resources() == LiveResources::default() {
                    break;
                }
                tokio::task::yield_now().await;
            }
            assert_eq!(closing.live_resources(), LiveResources::default());
            drop((closing, reservation, account, stop, registry, runtime));
            assert_retired(&original);
        }
    })
    .unwrap();
}

#[test]
fn hdfs_hd5_auth_paused_browsing_queries_without_vault_or_budget_debit() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let fixture = Fixture::new();
        let vault = Arc::clone(&fixture.vault);
        let (runtime, registry, request) = setup(&host, fixture, usize::MAX, peer::Case::Error(24));
        let stop = runtime::tests::stop();
        let reservation = runtime
            .reserve(&request, &stop)
            .await
            .unwrap_or_else(|_| panic!("reservation"));
        let failure = runtime
            .acquire(
                &request,
                Tick(15_000),
                Duration::from_secs(5),
                &reservation.account,
                &stop,
            )
            .await
            .err()
            .unwrap();
        assert_eq!(failure.error.browser().code, BrowserErrorCode::Unauthorized);
        let snapshot = runtime
            .hdfs_kdc_budget(BrowserInterest::ForegroundDirect)
            .unwrap()
            .unwrap();
        assert!(snapshot.auth_paused);
        let reads = vault.reads.load(Ordering::SeqCst);
        let begins = registry.begins.load(Ordering::SeqCst);
        for _ in 0..3 {
            let failure = runtime
                .reserve(&request, &runtime::tests::stop())
                .await
                .err()
                .unwrap();
            assert_eq!(failure.failure.code, BrowserErrorCode::Unauthorized);
            assert_eq!(
                runtime
                    .hdfs_kdc_budget(BrowserInterest::ForegroundDirect)
                    .unwrap()
                    .unwrap(),
                snapshot
            );
        }
        assert_eq!(vault.reads.load(Ordering::SeqCst), reads);
        assert_eq!(registry.begins.load(Ordering::SeqCst), begins);
        assert!(registry.queries.load(Ordering::SeqCst) >= 7);
        let runtime = Arc::new(runtime);
        let driver = crate::workspace_browser::driver::hdfs::HdfsDriver::new(
            runtime,
            Arc::new(
                crate::workspace_browser::driver::hdfs::BindingBudget::from_browser(
                    request.binding.clone().unwrap(),
                    &BrowserPolicy::pending_d8(PolicyEpoch(1)),
                ),
            ),
            request.directory.clone(),
            CapabilityEpoch(1),
            PolicyEpoch(1),
        );
        let refused = driver
            .prepare(request.clone(), driver.new_stop_handle(request.id))
            .await
            .err()
            .unwrap();
        assert_eq!(refused.failure.code, BrowserErrorCode::Unauthorized);
        assert_eq!(refused.cost.authentications, 0);
        assert!(refused.retained.is_none());
        assert_eq!(vault.reads.load(Ordering::SeqCst), reads);
        assert_eq!(registry.begins.load(Ordering::SeqCst), begins);
        drop(failure);
    })
    .unwrap();
}

#[test]
fn hdfs_hd5_actor_preserves_leaf_failures_and_joins_with_original_payment() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let fixture = Fixture::new();
        let (runtime, registry, mut request) =
            setup(&host, fixture, usize::MAX, peer::Case::Normal);
        request.limits.logical_requests = 3;
        let stop = runtime::tests::stop();
        let reservation = runtime
            .reserve(&request, &stop)
            .await
            .unwrap_or_else(|_| panic!("reservation"));
        let original = reservation.account.original_account_for_test();
        reservation.account.record(WorkCost {
            logical_requests: 2,
            ..WorkCost::default()
        });
        let mut acquired = runtime
            .acquire(
                &request,
                Tick(15_000),
                Duration::from_secs(5),
                &reservation.account,
                &stop,
            )
            .await
            .unwrap_or_else(|_| panic!("fictitious NN ready"));
        assert_eq!(registry.backend.calls.load(Ordering::SeqCst), 1);
        let before = reservation.account.cost();
        assert_eq!(before.source_bytes, 0); // the in-process peer does no socket IO
        let failure = acquired
            .nn
            .open_directory(
                &HdfsAbsolutePath::new("/warehouse").unwrap(),
                crate::workspace_browser::driver::hdfs::Attempt {
                    deadline: Tick(15_000),
                    remaining_socket_bytes: 1024,
                    remaining_attempts: 3,
                },
                &stop,
            )
            .await
            .err()
            .unwrap();
        assert_eq!(
            failure,
            crate::workspace_browser::driver::hdfs::NnError::Leaf(NnFailure::NotDirectory)
        );
        // A typed directory observation is projected only after the reply.
        // Ending transport must not close its original funding before finish.
        assert!(!original.snapshot().admission_closed);
        let observation = reservation
            .account
            .reserve_projection(std::mem::size_of::<NativeBatch>())
            .unwrap();
        drop(observation);
        let result = acquired
            .nn
            .close()
            .unwrap()
            .retire(CleanupAllowance {
                calls: 0,
                bytes: 0,
                tasks: 1,
                deadline: Tick(5_000),
            })
            .await;
        assert!(result.remaining.is_none());
        assert!(result.waited_tasks <= 1);
        assert_eq!(reservation.account.cost(), before);
        drop((result, reservation, runtime));
        assert_retired(&original);
    })
    .unwrap();
}

#[test]
fn hdfs_hd5_retirement_timeout_keeps_task_without_pinning_closed_channel() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let (runtime, registry, request) =
            setup(&host, Fixture::new(), usize::MAX, peer::Case::Normal);
        registry.backend.retire_hold.store(true, Ordering::Release);
        let stop = runtime::tests::stop();
        let reservation = runtime
            .reserve(&request, &stop)
            .await
            .unwrap_or_else(|_| panic!("reservation"));
        let original = reservation.account.original_account_for_test();
        let acquired = runtime
            .acquire(
                &request,
                Tick(15_000),
                Duration::from_secs(5),
                &reservation.account,
                &stop,
            )
            .await
            .unwrap_or_else(|_| panic!("fictitious NN ready"));
        let retired = acquired
            .nn
            .close()
            .unwrap()
            .retire(CleanupAllowance {
                calls: 0,
                bytes: 0,
                tasks: 1,
                deadline: Tick(runtime.now().0 + 2),
            })
            .await;
        assert_eq!(retired.waited_tasks, 1);
        let remaining = retired.remaining.unwrap();
        let live = remaining.live_resources();
        assert!(live.tasks > 0);
        assert_eq!(
            (live.permits, live.sockets, live.file_descriptors),
            (0, 0, 0)
        );
        assert_eq!(registry.backend.reached.load(Ordering::Acquire), 5);
        assert!(original.snapshot().live.tasks > 0);
        registry.backend.retire_gate.release();
        for _ in 0..10 {
            if remaining.live_resources() == LiveResources::default() {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert_eq!(remaining.live_resources(), LiveResources::default());
        drop((remaining, reservation, registry, runtime));
        assert_retired(&original);
    })
    .unwrap();
}

#[test]
fn hdfs_hd5_dropped_acquire_future_stops_and_preserves_the_original_vault_owner() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let fixture = Fixture::new();
        fixture.vault.hold.store(true, Ordering::Release);
        let vault = Arc::clone(&fixture.vault);
        let (runtime, registry, request) = setup(&host, fixture, 0, peer::Case::Normal);
        let stop = runtime::tests::stop();
        let reservation = runtime
            .reserve(&request, &stop)
            .await
            .unwrap_or_else(|_| panic!("reservation"));
        let original = reservation.account.original_account_for_test();
        let mut acquiring = Box::pin(runtime.acquire(
            &request,
            Tick(15_000),
            Duration::from_secs(5),
            &reservation.account,
            &stop,
        ));
        assert!(poll(acquiring.as_mut()).is_pending());
        tokio::task::yield_now().await;
        assert_eq!(vault.reads.load(Ordering::SeqCst), 1);
        drop(acquiring);
        tokio::task::yield_now().await;
        assert!(original.snapshot().live.tasks > 0);
        assert_eq!(registry.backend.io.calls.load(Ordering::SeqCst), 0);
        vault.gate.release();
        for _ in 0..10 {
            tokio::task::yield_now().await;
            runtime
                .hdfs_kdc_budget(BrowserInterest::ForegroundDirect)
                .unwrap();
            if original.snapshot().live.tasks == 0 {
                break;
            }
        }
        assert_eq!(original.snapshot().live.tasks, 0);
        assert_eq!(reservation.account.cost().authentications, 0);
        drop((reservation, registry, runtime));
        assert_retired(&original);
    })
    .unwrap();
}

#[test]
fn hdfs_hd5_refuses_a_panicked_vault_and_retires_its_original_owner() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let fixture = Fixture::new();
        fixture.vault.panic.store(true, Ordering::Release);
        let (runtime, registry, request) = setup(&host, fixture, 0, peer::Case::Normal);
        let stop = runtime::tests::stop();
        let reservation = runtime
            .reserve(&request, &stop)
            .await
            .unwrap_or_else(|_| panic!("reservation"));
        let original = reservation.account.original_account_for_test();
        let failure = runtime
            .acquire(
                &request,
                Tick(15_000),
                Duration::from_secs(5),
                &reservation.account,
                &stop,
            )
            .await
            .err()
            .unwrap();
        assert_eq!(
            failure.error,
            crate::workspace_browser::driver::hdfs::AcquisitionError::Host(
                HdfsAccessFailure::TaskFailed
            )
        );
        let remaining = failure.retained.unwrap();
        for _ in 0..10 {
            if remaining.live_resources() == LiveResources::default() {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert_eq!(remaining.live_resources(), LiveResources::default());
        assert_eq!(registry.backend.io.calls.load(Ordering::SeqCst), 0);
        drop((remaining, reservation, registry, runtime));
        assert_retired(&original);
    })
    .unwrap();
}

#[test]
fn hdfs_hd5_nn_wait_cancellation_drops_the_original_paid_io_future() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let mut fixture = Fixture::new();
        let operation = fixture.operation("alice");
        let original = operation.account();
        let baseline = original.snapshot().live;
        let payment = original.reserve_owned(128).unwrap();
        let io = async move {
            let _payment = payment;
            std::future::pending::<prisena_hdfs_nn::Result<()>>().await
        };
        let mut waiting = Box::pin(nn_wait(&operation.control, io));
        assert!(poll(waiting.as_mut()).is_pending());
        operation.cancel_handle().cancel();
        assert_eq!(waiting.await, Err(NnFailure::Canceled));
        assert_eq!(original.snapshot().live, baseline);
        drop(operation);
        assert_retired(&original);
    })
    .unwrap();
}

#[test]
fn hdfs_repair_nn_refusals_do_not_mutate_synthetic_or_kdc_binding_policy() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        for reason in [
            NnFailure::Io,
            NnFailure::WrongCredential,
            NnFailure::Protection,
            NnFailure::Revoked,
        ] {
            let (runtime, registry, request) = setup_failure(
                &host,
                Fixture::new(),
                usize::MAX,
                peer::Case::Normal,
                reason,
            );
            let runtime = Arc::new(runtime);
            let driver = native_driver(runtime.clone(), &request);
            let stop = driver.new_stop_handle(request.id);
            let prepared = driver
                .prepare(request.clone(), stop.clone())
                .await
                .unwrap_or_else(|e| panic!("prepare: {:?}", e.failure.code));
            let original = registry.last_account.lock().unwrap().take().unwrap();
            let mut operation = driver
                .begin(
                    prepared.into_operation().unwrap(),
                    NamespaceWork::Enumerate(EnumerationStart::Beginning),
                    stop,
                    runtime::test_authority::TestAuthority::new(runtime.clone()),
                )
                .unwrap_or_else(|e| panic!("begin: {:?}", e.failure.code));
            let error = match operation
                .next(BatchDemand {
                    entries: 500,
                    retained_bytes: 1024 * 1024,
                    backpressure_budget: Duration::from_secs(1),
                })
                .await
            {
                DriverStep::Failed(error) => error,
                _ => panic!("expected fixed NN refusal"),
            };
            assert_eq!(
                error,
                crate::workspace_browser::driver::hdfs::NnError::Leaf(reason).browser()
            );
            assert!(
                runtime::test_authority::synthetic_binding_ready(&driver),
                "native NN refusal must not sample jitter or pause the synthetic Binding"
            );
            assert!(
                !runtime
                    .hdfs_kdc_budget(BrowserInterest::ForegroundDirect)
                    .unwrap()
                    .unwrap()
                    .auth_paused
            );
            let settled = operation.finish(FinishReason::Failed(error)).await;
            assert!(settled.settlement.remaining.is_none());
            assert_retired(&original);
        }
    })
    .unwrap();
}
