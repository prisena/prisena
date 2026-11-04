//! In-process design evidence only; no fixture/network or real identity.
use super::*;

pub(crate) fn request(binding: BindingRevision) -> PreparationRequest {
    let directory = DirectoryBinding {
        expected_identity: None,
        owner: NativeOwner {
            window: OwnerId(1),
            document: OwnerDocumentEpoch(1),
        },
        root: BrowserRootId("hdfs.test.root".into()),
        mount_epoch: MountAuthorityEpoch(1),
        directory_epoch: DirectoryBindingEpoch::after(0).unwrap(),
        locator: b"/warehouse".to_vec(),
    };
    PreparationRequest {
        native_retry_origin: PreparationRetryOrigin::None,
        id: OperationId(1),
        owner: directory.owner.clone(),
        pass: PassId(1),
        binding: Some(binding),
        directory,
        scope: NativeScope::Directory,
        query: BrowserQuery {
            sort: BrowserSort::SourceOrder,
            name_filter: None,
        },
        purpose: OperationPurpose::InitialEnumeration,
        limits: SliceLimits {
            logical_requests: 64,
            physical_attempts: 192,
            batches: 64,
            entries: 5000,
            source_bytes: 64 * 1024 * 1024,
            retained_bytes: 32 * 1024 * 1024,
            wall: Duration::from_secs(15),
            connect: Duration::from_secs(5),
            handshake_input_bytes: 8 * 1024 * 1024,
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
pub(crate) fn stop() -> HdfsStop {
    HdfsStop {
        operation: OperationId(1),
        state: Arc::new(StopState {
            stopped: AtomicBool::new(false),
            changed: Notify::new(),
        }),
    }
}
pub(crate) fn clock() -> Arc<dyn BrowserClock> {
    let origin = Instant::now();
    Arc::new(move || Tick(u64::try_from(origin.elapsed().as_millis()).unwrap()))
}

#[test]
fn refuses_stopped_and_overfull_typed_exchange_without_replaying() {
    let exchange: Exchange = Exchange::default();
    let account = ledger::HdfsAggregate::global()
        .begin_host_operation(Instant::now() + Duration::from_secs(10))
        .unwrap();
    let command = || Command::Open {
        path: HdfsAbsolutePath::new("/warehouse").unwrap(),
        deadline: Instant::now(),
        _path_payment: account.reserve_owned(10).unwrap(),
    };
    exchange.send(command()).unwrap();
    assert_eq!(exchange.send(command()), Err(HdfsAccessFailure::Protocol));
    exchange.close();
    assert_eq!(exchange.send(command()), Err(HdfsAccessFailure::Canceled));
    assert_eq!(
        exchange.publish(Reply::Ready(Ok(Instant::now()))),
        Err(HdfsAccessFailure::Canceled)
    );
}

#[test]
fn host_budget_keeps_exact_retry_time_and_pause_categories() {
    let retry_at = Instant::now() + Duration::from_secs(15);
    let mut snapshot = HdfsKdcBudgetSnapshot {
        used: 1,
        automatic_used: 0,
        auth_paused: false,
        automatic_paused: false,
        refusal: Some(HdfsKdcRefusal::RateLimited),
        retry_at: Some(retry_at),
    };
    assert!(budget_preflight(snapshot).is_ok());
    assert_eq!(snapshot.retry_at, Some(retry_at));
    snapshot.auth_paused = true;
    snapshot.refusal = Some(HdfsKdcRefusal::AuthPaused);
    assert_eq!(
        budget_preflight(snapshot).unwrap_err().code,
        BrowserErrorCode::Unauthorized
    );
    for reason in [
        prisena_hdfs_nn::LimitReason::ConnectionCalls,
        prisena_hdfs_nn::LimitReason::Frame,
        prisena_hdfs_nn::LimitReason::ConnectionStreamBytes,
    ] {
        assert_eq!(
            access_failure(HdfsAccessFailure::NameNode(LeafFailure::Limit(reason))),
            policy::nn_failure(LeafFailure::Limit(reason))
        );
    }
}

#[test]
fn hdfs_b_hd9_reserves_before_slice_and_priority_precedes_background() {
    HdfsHostRuntime::new()
        .unwrap()
        .block_on(async {
            let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK
                .lock()
                .await;
            // Only the one test uses scheduling slots at a time; other HD-1
            // acquisition tests share this original global aggregate as well.
            let aggregate = ledger::HdfsAggregate::global();
            let until = Instant::now() + Duration::from_secs(10);
            let a = aggregate
                .reserve_nn_channel(ledger::NnChannelClass::Foreground, until)
                .await
                .unwrap();
            let b = aggregate
                .reserve_nn_channel(ledger::NnChannelClass::Foreground, until)
                .await
                .unwrap();
            let c = aggregate
                .reserve_nn_channel(ledger::NnChannelClass::Foreground, until)
                .await
                .unwrap();
            let mut background =
                Box::pin(aggregate.reserve_nn_channel(ledger::NnChannelClass::Background, until));
            assert!(
                background
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            );
            let priority = aggregate
                .reserve_nn_channel(ledger::NnChannelClass::Priority, until)
                .await
                .unwrap();
            drop(a);
            assert!(
                background
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            );
            drop(priority);
            let background_one = background.await.unwrap();
            let mut background_two =
                Box::pin(aggregate.reserve_nn_channel(ledger::NnChannelClass::Background, until));
            assert!(
                background_two
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            );
            // A priority waiter is registered while all four slots are full.
            let d = aggregate
                .reserve_nn_channel(ledger::NnChannelClass::Foreground, until)
                .await
                .unwrap();
            let mut priority =
                Box::pin(aggregate.reserve_nn_channel(ledger::NnChannelClass::Priority, until));
            assert!(
                priority
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            );
            drop(background_one);
            assert!(
                background_two
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            );
            let priority = priority.await.unwrap();
            drop((b, c, d, priority));
            drop(background_two.await.unwrap());
        })
        .unwrap();
}

struct SnapshotRegistry {
    retry: Mutex<Option<Instant>>,
    begins: AtomicU64,
    queries: AtomicU64,
    kinds: Mutex<Vec<HdfsAcquisitionKind>>,
    refusal: Mutex<Option<HdfsKdcRefusal>>,
}
impl DiscoveryAuthority for SnapshotRegistry {
    fn budget(
        &self,
        _: &BindingRevision,
        kind: HdfsAcquisitionKind,
    ) -> Result<HdfsKdcBudgetSnapshot, HdfsAccessFailure> {
        self.queries.fetch_add(1, Ordering::SeqCst);
        self.kinds.lock().unwrap().push(kind);
        let refusal = *self.refusal.lock().unwrap();
        let retry = *self.retry.lock().unwrap();
        let waiting = retry.is_some_and(|at| Instant::now() < at);
        Ok(HdfsKdcBudgetSnapshot {
            used: u8::from(waiting),
            automatic_used: 0,
            auth_paused: refusal == Some(HdfsKdcRefusal::AuthPaused),
            automatic_paused: refusal == Some(HdfsKdcRefusal::AutomaticPaused),
            refusal: refusal.or(waiting.then_some(HdfsKdcRefusal::RateLimited)),
            retry_at: retry.filter(|_| waiting),
        })
    }
    fn begin(
        &self,
        _: &BindingRevision,
        _: HdfsAcquisitionKind,
        _: ledger::OperationAccount,
        _: Option<HdfsAcquisitionAdmission>,
    ) -> Result<HdfsDiscoveryBegin, HdfsAccessFailure> {
        self.begins.fetch_add(1, Ordering::SeqCst);
        Err(HdfsAccessFailure::Authority)
    }
}
fn reservation_fixture(
    host: &HdfsHostRuntime,
    retry: Option<Instant>,
) -> (NativeRuntime, Arc<SnapshotRegistry>, PreparationRequest) {
    let binding = BindingRevision {
        connection: "fictional.connection".into(),
        revision: "fictional.revision".into(),
        binding: "fictional.binding".into(),
        endpoint: "nn".into(),
        trust_epoch: 1,
    };
    let request = request(binding.clone());
    let registry = Arc::new(SnapshotRegistry {
        retry: Mutex::new(retry),
        begins: AtomicU64::new(0),
        queries: AtomicU64::new(0),
        kinds: Mutex::default(),
        refusal: Mutex::default(),
    });
    let runtime = NativeRuntime::new(
        clock(),
        registry.clone(),
        binding,
        request.directory.clone(),
        ScopeId {
            root_generation: 1,
            authorization_nonce: [1; 16],
        },
        host,
    )
    .unwrap();
    (runtime, registry, request)
}

#[test]
fn hdfs_hd5_snapshot_retry_and_channel_wait_are_cancelable_and_precede_slice_time() {
    let host = HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK
            .lock()
            .await;
        let retry = Instant::now() + Duration::from_secs(10);
        let (runtime, registry, request) = reservation_fixture(&host, Some(retry));
        let stop = stop();
        let root_baseline = runtime.root_account.retained();
        let mut reserving = Box::pin(runtime.reserve(&request, &stop));
        assert!(
            reserving
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
        stop.request_stop(StopReason::Cancelled);
        assert_eq!(
            reserving.await.err().unwrap().failure.code,
            BrowserErrorCode::Cancelled
        );
        assert_eq!(runtime.root_account.retained(), root_baseline);
        *registry.retry.lock().unwrap() = None;
        let reservation = runtime
            .reserve(&request, &super::tests::stop())
            .await
            .unwrap_or_else(|_| panic!("reservation"));
        assert!(registry.queries.load(Ordering::SeqCst) >= 2);
        assert_eq!(registry.begins.load(Ordering::SeqCst), 0);
        assert_eq!(reservation.account.cost().authentications, 0);
        drop(reservation);

        let aggregate = ledger::HdfsAggregate::global();
        let until = Instant::now() + Duration::from_secs(10);
        let mut channels = Vec::new();
        for _ in 0..4 {
            channels.push(
                aggregate
                    .reserve_nn_channel(ledger::NnChannelClass::Foreground, until)
                    .await
                    .unwrap(),
            );
        }
        let channel_stop = super::tests::stop();
        let mut canceled = Box::pin(runtime.reserve(&request, &channel_stop));
        assert!(
            canceled
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
        channel_stop.request_stop(StopReason::Cancelled);
        assert_eq!(
            canceled.await.err().unwrap().failure.code,
            BrowserErrorCode::Cancelled
        );
        assert_eq!(runtime.root_account.retained(), root_baseline);
        let stop = super::tests::stop();
        let earliest = Instant::now() + request.limits.wall;
        let mut reserving = Box::pin(runtime.reserve(&request, &stop));
        assert!(
            reserving
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
        tokio::time::sleep(Duration::from_millis(2)).await;
        drop(channels.pop());
        let reservation = reserving.await.unwrap_or_else(|_| panic!("reservation"));
        assert!(reservation.account.original.deadline() > earliest);
        drop((reservation, channels));
        assert_eq!(runtime.root_account.retained(), root_baseline);
    })
    .unwrap();
}

#[test]
fn hdfs_hd7_projection_keeps_original_root_payment_and_background_stays_disabled() {
    let host = HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK
            .lock()
            .await;
        let (runtime, registry, mut request) = reservation_fixture(&host, None);
        let baseline = runtime.root_account.retained();
        let reservation = runtime
            .reserve(&request, &stop())
            .await
            .unwrap_or_else(|_| panic!("reservation"));
        let projection = reservation.account.reserve_projection(1024).unwrap();
        assert!(
            reservation
                .account
                .reserve_projection(32 * 1024 * 1024)
                .is_err()
        );
        assert!(!reservation.account.original.snapshot().accounting_fault);
        drop(reservation);
        assert!(runtime.root_account.retained().bytes > baseline.bytes);
        drop(projection);
        assert_eq!(runtime.root_account.retained(), baseline);
        request.scheduling_class = BrowserInterest::BackgroundCalibration;
        assert_eq!(
            runtime
                .reserve(&request, &stop())
                .await
                .err()
                .unwrap()
                .failure
                .limiting_axis,
            Some(BrowserLimitReason::Authorization)
        );
        assert_eq!(registry.begins.load(Ordering::SeqCst), 0);
    })
    .unwrap();
}

#[test]
fn hdfs_round2_child_state_payment_outlives_the_driver_until_last_alias() {
    let host = HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK
            .lock()
            .await;
        let (runtime, _, request) = reservation_fixture(&host, None);
        let runtime = Arc::new(runtime);
        let baseline = runtime.root_account.retained();
        let reservation = runtime
            .reserve(&request, &stop())
            .await
            .unwrap_or_else(|_| panic!("reservation"));
        let driver = HdfsDriver::new(
            runtime.clone(),
            Arc::new(BindingBudget::from_browser(
                request.binding.clone().unwrap(),
                &BrowserPolicy::proposed_v1(PolicyEpoch(1)),
            )),
            request.directory.clone(),
            CapabilityEpoch(1),
            PolicyEpoch(1),
        );
        let mut child = request.directory.clone();
        child.locator = b"/warehouse/child".to_vec();
        let state = driver
            .reserve_directory_state(&child, &reservation.account)
            .unwrap();
        drop(reservation);
        let with_state = runtime.root_account.retained();
        assert!(with_state.bytes > baseline.bytes);
        drop(driver);
        assert_eq!(
            runtime.root_account.retained(),
            with_state,
            "a surviving operation's directory state must retain its original payment"
        );
        drop(state);
        assert_eq!(runtime.root_account.retained(), baseline);
    })
    .unwrap();
}

#[test]
fn hdfs_round2_root_state_payment_outlives_the_runtime_until_last_alias() {
    let host = HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK
            .lock()
            .await;
        let (runtime, _, request) = reservation_fixture(&host, None);
        let runtime = Arc::new(runtime);
        let root = runtime.root_account.clone();
        let driver = HdfsDriver::new(
            runtime.clone(),
            Arc::new(BindingBudget::from_browser(
                request.binding.clone().unwrap(),
                &BrowserPolicy::proposed_v1(PolicyEpoch(1)),
            )),
            request.directory.clone(),
            CapabilityEpoch(1),
            PolicyEpoch(1),
        );
        let state = driver.known_state(&request.directory).unwrap().unwrap();
        drop(driver);
        drop(runtime);
        let retained_with_alias = root.retained();
        drop(state);
        assert!(
            root.retained().bytes < retained_with_alias.bytes,
            "the Root state must remain paid even after its Runtime retires"
        );
    })
    .unwrap();
}

#[test]
fn hdfs_repair_error_categories_do_not_turn_limits_and_clock_into_trust_or_revocation() {
    use crate::connection_registry::hdfs_access::HdfsKdcFailure;
    use prisena_hdfs_auth::AuthFailure;
    for (error, code, axis) in [
        (
            HdfsAccessFailure::Deadline,
            BrowserErrorCode::OperationExpired,
            None,
        ),
        (
            HdfsAccessFailure::DnsNotImplemented,
            BrowserErrorCode::UnsupportedPath,
            None,
        ),
        (
            HdfsAccessFailure::UnsupportedPath,
            BrowserErrorCode::UnsupportedPath,
            None,
        ),
        (
            HdfsAccessFailure::Protocol,
            BrowserErrorCode::Protocol,
            None,
        ),
        (
            HdfsAccessFailure::Kdc(HdfsKdcFailure::ClockSkew),
            BrowserErrorCode::Protocol,
            None,
        ),
        (
            HdfsAccessFailure::Kdc(HdfsKdcFailure::EnctypePolicy),
            BrowserErrorCode::UnsupportedPath,
            None,
        ),
        (
            HdfsAccessFailure::Authentication(AuthFailure::CurrentKeyMissing),
            BrowserErrorCode::UnsupportedPath,
            None,
        ),
        (
            HdfsAccessFailure::Authentication(AuthFailure::Provider(
                krb5::host::HostFailure::Deadline,
            )),
            BrowserErrorCode::OperationExpired,
            None,
        ),
        (
            HdfsAccessFailure::Authentication(AuthFailure::Provider(
                krb5::host::HostFailure::Clock,
            )),
            BrowserErrorCode::Protocol,
            None,
        ),
        (
            HdfsAccessFailure::DiscoveryLimit(HdfsDiscoveryLimit::Requests),
            BrowserErrorCode::Limit,
            Some(BrowserLimitReason::Requests),
        ),
        (
            HdfsAccessFailure::DiscoveryLimit(HdfsDiscoveryLimit::Bytes),
            BrowserErrorCode::Limit,
            Some(BrowserLimitReason::Bytes),
        ),
    ] {
        let failure = access_failure(error);
        assert_eq!((failure.code, failure.limiting_axis), (code, axis));
    }
    assert_eq!(
        nn_access_error(HdfsAccessFailure::Deadline),
        NnError::Leaf(LeafFailure::Deadline)
    );
    assert_eq!(
        nn_access_error(HdfsAccessFailure::Protocol),
        NnError::Leaf(LeafFailure::Protocol)
    );
}

#[test]
fn hdfs_repair_account_deadline_and_projection_error_share_the_frozen_start() {
    let host = HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK
            .lock()
            .await;
        let (runtime, _, mut request) = reservation_fixture(&host, None);
        request.limits.wall = Duration::from_millis(50);
        let reservation = runtime
            .reserve(&request, &stop())
            .await
            .unwrap_or_else(|_| panic!("reservation"));
        let account = &reservation.account;
        assert_eq!(
            account.started_instant + request.limits.wall,
            account.original.deadline()
        );
        assert_eq!(runtime.started_at(account), Some(account.started_at));
        tokio::time::sleep(Duration::from_millis(55)).await;
        let failure = account.reserve_projection(16).err().unwrap();
        assert_eq!(failure.code, BrowserErrorCode::OperationExpired);
        assert_eq!(failure.limiting_axis, None);
    })
    .unwrap();
}

#[test]
fn hdfs_ready_rejection_control_is_paid_without_observing_itself_as_live() {
    let host = HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK
            .lock()
            .await;
        let (runtime, registry, request) = reservation_fixture(&host, None);
        let reservation = runtime
            .reserve(&request, &stop())
            .await
            .unwrap_or_else(|_| panic!("reservation"));
        let account = &reservation.account;
        let before = account.original.snapshot().live;
        let control = account
            .reserve_control(std::mem::size_of::<RejectedGrant<NativeRuntime>>())
            .unwrap();
        assert!(account.original.snapshot().live.bytes > before.bytes);
        assert_eq!(
            account.live_resources(),
            LiveResources::default(),
            "control payment is not a projection"
        );
        drop(control);
        assert_eq!(account.original.snapshot().live, before);
        assert!(account.reserve_control(usize::MAX).is_err());
        assert_eq!(account.original.snapshot().live, before);
        assert_eq!(registry.begins.load(Ordering::SeqCst), 0);
    })
    .unwrap();
}

#[test]
fn hdfs_hd7_native_reservation_uses_original_host_budget_kinds_without_acquiring() {
    let host = HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK
            .lock()
            .await;
        let (runtime, registry, mut request) = reservation_fixture(&host, None);
        let baseline = runtime.root_account.retained();
        for (class, kind) in [
            (
                BrowserInterest::VisibleDirectory,
                HdfsAcquisitionKind::AutomaticVisible,
            ),
            (
                BrowserInterest::ExpandedDirectory,
                HdfsAcquisitionKind::AutomaticExpanded,
            ),
        ] {
            request.scheduling_class = class;
            request.native_retry_origin = PreparationRetryOrigin::None;
            assert!(
                runtime
                    .hdfs_kdc_budget(class)
                    .unwrap()
                    .unwrap()
                    .refusal
                    .is_none()
            );
            let reservation = runtime
                .reserve(&request, &stop())
                .await
                .unwrap_or_else(|_| panic!("original automatic reservation"));
            assert_eq!(registry.kinds.lock().unwrap().last(), Some(&kind));
            assert_eq!(reservation.account.cost().authentications, 0);
            assert_eq!(registry.begins.load(Ordering::SeqCst), 0);
            drop(reservation);
            assert_eq!(runtime.root_account.retained(), baseline);
        }
        let queries = registry.queries.load(Ordering::SeqCst);
        request.native_retry_origin = PreparationRetryOrigin::NativeExplicitRetry;
        assert_eq!(
            runtime
                .reserve(&request, &stop())
                .await
                .err()
                .unwrap()
                .failure
                .code,
            BrowserErrorCode::UnsupportedPath
        );
        assert_eq!(registry.queries.load(Ordering::SeqCst), queries);
        assert_eq!(runtime.root_account.retained(), baseline);
    })
    .unwrap();
}

#[test]
fn hdfs_hd7_native_authentication_and_policy_pauses_refuse_before_original_reservation() {
    let host = HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK
            .lock()
            .await;
        let (runtime, registry, mut request) = reservation_fixture(&host, None);
        let baseline = runtime.root_account.retained();
        request.scheduling_class = BrowserInterest::VisibleDirectory;
        for (refusal, expected) in [
            (HdfsKdcRefusal::AuthPaused, BrowserErrorCode::Unauthorized),
            (HdfsKdcRefusal::AutomaticPaused, BrowserErrorCode::Limit),
        ] {
            *registry.refusal.lock().unwrap() = Some(refusal);
            assert_eq!(
                runtime
                    .reserve(&request, &stop())
                    .await
                    .err()
                    .unwrap()
                    .failure
                    .code,
                expected
            );
            assert_eq!(registry.begins.load(Ordering::SeqCst), 0);
            assert_eq!(runtime.root_account.retained(), baseline);
        }
        *registry.refusal.lock().unwrap() = None;
        let reservation = runtime
            .reserve(&request, &stop())
            .await
            .unwrap_or_else(|_| panic!("fresh Host snapshot after recovery"));
        assert_eq!(registry.begins.load(Ordering::SeqCst), 0);
        drop(reservation);
        assert_eq!(runtime.root_account.retained(), baseline);
    })
    .unwrap();
}
