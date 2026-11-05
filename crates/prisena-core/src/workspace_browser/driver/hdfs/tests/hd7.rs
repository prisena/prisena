//! HD-7 candidate design evidence. Real HDFS Driver/Core/Scheduler; only the
//! admitted NameNode/account peer and clock are finite in-process fixtures.
//! No native credential, external service or C1/WP-H2 qualification is created.
use super::*;
use crate::workspace_browser::browser::{Command, RootRegistration, StorageBrowser};
use crate::workspace_browser::policy::{Policy, hdfs as cadence};

type Browser = StorageBrowser<HdfsDriver<MockRuntime>>;
fn browser(
    events: Vec<Event>,
    active: bool,
    interest: BrowserInterest,
) -> (Arc<MockRuntime>, Browser, BrowserViewRef) {
    let h = harness(events);
    let runtime = h.runtime.clone();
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
            calibration: BrowserCalibrationMode::BudgetedWhileActivated,
            activated: active,
        })
        .unwrap();
    let receipt = browser.command(
        &original.owner,
        Command::Observe(Box::new(BrowserObserveRequest {
            request_sequence: 1,
            existing: None,
            root: original.root,
            directory: BrowserDirectoryRef::Root,
            interest,
            activation: BrowserActivationIntent::PreserveActivation,
            query: BrowserQuery {
                sort: BrowserSort::SourceOrder,
                name_filter: None,
            },
            freshness: BrowserFreshnessDemand::Reconcile,
            window_rows: 10,
            pins: BrowserPins {
                focus: None,
                selected: vec![],
                expanded: vec![],
                range: None,
            },
        })),
    );
    let BrowserCommandReceipt::Sequenced {
        outcome: BrowserReceiptOutcome::Observed { view },
        ..
    } = receipt
    else {
        panic!("original observed Root")
    };
    (runtime, browser, view)
}
async fn pump(browser: &mut Browser) {
    for _ in 0..100 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
}
fn requests(runtime: &MockRuntime) -> Vec<PreparationRequest> {
    runtime.fixture.requests.lock().unwrap().clone()
}

#[test]
fn hd7_policy_uses_sixty_second_automatic_interval_and_scope_floors() {
    let proposal = BrowserPolicy::proposed_v1(PolicyEpoch(1));
    let p = Policy::resolve(&proposal).unwrap();
    let acquisition = policy::AcquisitionPolicy::from_browser(&proposal).unwrap();
    assert_eq!(acquisition.count, 1);
    assert_eq!(acquisition.interval, Duration::from_secs(60));
    assert_eq!(p.scheduler.rate_interval, Duration::from_secs(1));
    assert_eq!(
        p.hdfs_calibration_interval(BrowserInterest::VisibleDirectory),
        Duration::from_secs(300)
    );
    assert_eq!(
        p.hdfs_calibration_interval(BrowserInterest::ExpandedDirectory),
        Duration::from_secs(900)
    );
    for interest in [
        BrowserInterest::BackgroundCalibration,
        BrowserInterest::BackgroundRecognition,
    ] {
        assert_eq!(p.hdfs_calibration_interval(interest), Duration::MAX);
        assert!(!policy::supported_class(interest));
    }
    let permission = failure(BrowserErrorCode::PermissionDenied);
    assert_eq!(
        p.hdfs_recovery_interval(BrowserInterest::VisibleDirectory, &permission, 1),
        Duration::from_secs(900)
    );
    let network = failure(BrowserErrorCode::EndpointUnavailable);
    assert_eq!(
        [0, 1, 2, 3, 4, 30].map(|n| p
            .hdfs_recovery_interval(BrowserInterest::VisibleDirectory, &network, n)
            .as_secs()),
        [300, 300, 600, 1200, 1800, 1800]
    );
    let budget = BindingBudget::from_browser(binding(), &proposal);
    assert_eq!(budget.permission_retry_after(Tick(0)), Some(Tick(900_000)));
    budget
        .admit(Tick(0), BrowserInterest::VisibleDirectory)
        .unwrap();
    assert!(
        budget
            .admit(Tick(59_999), BrowserInterest::ExpandedDirectory)
            .is_err()
    );
    budget
        .admit(Tick(60_000), BrowserInterest::ExpandedDirectory)
        .unwrap();
    assert_eq!(cadence::PERMISSION_RECHECK, Duration::from_secs(900));
}

#[tokio::test]
async fn hd7_visible_calibration_is_automatic_without_native_explicit_retry() {
    let (runtime, mut browser, _) = browser(
        vec![opened(), batch(&["a"], 0), opened(), batch(&["b"], 0)],
        true,
        BrowserInterest::ForegroundDirect,
    );
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    runtime.clock.advance(299_999);
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    runtime.clock.advance(1);
    pump(&mut browser).await;
    let requests = requests(&runtime);
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[0].scheduling_class,
        BrowserInterest::ForegroundDirect
    );
    assert_eq!(
        requests[1].scheduling_class,
        BrowserInterest::VisibleDirectory
    );
    assert_eq!(requests[1].purpose, OperationPurpose::Reconcile);
    assert_eq!(
        requests[1].native_retry_origin,
        PreparationRetryOrigin::None
    );
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn hd7_expanded_scope_waits_nine_hundred_seconds() {
    let (runtime, mut browser, _) = browser(
        vec![opened(), batch(&["a"], 0), opened(), batch(&["b"], 0)],
        true,
        BrowserInterest::ExpandedDirectory,
    );
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    runtime.clock.advance(899_999);
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    runtime.clock.advance(1);
    pump(&mut browser).await;
    assert_eq!(requests(&runtime).len(), 2);
    assert!(
        requests(&runtime)
            .iter()
            .all(|r| r.scheduling_class == BrowserInterest::ExpandedDirectory
                && r.native_retry_origin == PreparationRetryOrigin::None)
    );
}

#[tokio::test]
async fn hd7_permission_pause_recheck_retains_nine_hundred_second_floor() {
    let (runtime, mut browser, _) = browser(
        vec![
            opened(),
            Event::Error(NnFailure::AccessDenied),
            opened(),
            batch(&["a"], 0),
        ],
        true,
        BrowserInterest::ForegroundDirect,
    );
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    runtime.clock.advance(899_999);
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    runtime.clock.advance(1);
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 2);
    assert_eq!(
        requests(&runtime)[1].native_retry_origin,
        PreparationRetryOrigin::None
    );
}

#[tokio::test]
async fn hd7_background_and_unactivated_scopes_never_schedule_discovery() {
    for (active, interest) in [
        (false, BrowserInterest::VisibleDirectory),
        (false, BrowserInterest::ExpandedDirectory),
        (true, BrowserInterest::BackgroundCalibration),
    ] {
        let (runtime, mut browser, _) = browser(vec![], active, interest);
        pump(&mut browser).await;
        runtime.clock.advance(3_600_000);
        pump(&mut browser).await;
        assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 0);
        assert!(requests(&runtime).is_empty());
    }
}

#[tokio::test]
async fn hd7_vault_lock_blocks_new_work_and_unlock_only_recovers_credentials() {
    let (runtime, mut browser, _) = browser(
        vec![opened(), batch(&["a"], 0), opened(), batch(&["b"], 0)],
        true,
        BrowserInterest::ForegroundDirect,
    );
    pump(&mut browser).await;
    browser.credentials_locked();
    // The native vault is the actual gate. Its hint alone grants no authority.
    browser.authority.set_vault_locked(true);
    runtime.clock.advance(300_000);
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    browser.credentials_available();
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 2);
    assert_eq!(
        requests(&runtime)[1].scheduling_class,
        BrowserInterest::VisibleDirectory
    );
    assert_eq!(
        requests(&runtime)[1].native_retry_origin,
        PreparationRetryOrigin::None
    );
}

#[tokio::test]
async fn hd7_unlock_hint_does_not_clear_authentication_pause() {
    let (runtime, mut browser, _) = browser(vec![], true, BrowserInterest::VisibleDirectory);
    runtime
        .fixture
        .logins
        .lock()
        .unwrap()
        .push_back(Login::Fail(AcquisitionError::Preauthentication));
    pump(&mut browser).await;
    browser.credentials_available();
    runtime.clock.advance(3_600_000);
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    assert_eq!(requests(&runtime).len(), 1);
}

#[tokio::test]
async fn hd7_revocation_and_root_retirement_stop_future_calibration() {
    for revoke in [false, true] {
        let (runtime, mut browser, _) = browser(
            vec![opened(), batch(&["a"], 0)],
            true,
            BrowserInterest::ForegroundDirect,
        );
        pump(&mut browser).await;
        if revoke {
            browser.revoke(&binding());
        } else {
            browser.remove_root(directory().owner.window, &directory().root);
        }
        runtime.clock.advance(3_600_000);
        pump(&mut browser).await;
        assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
        assert_eq!(requests(&runtime).len(), 1);
        assert_eq!(runtime.pool.state.lock().unwrap().channels, 0);
    }
}

#[tokio::test]
async fn hd7_background_and_forged_automatic_retry_refuse_before_reservation() {
    let h = harness(vec![]);
    for (class, origin) in [
        (
            BrowserInterest::BackgroundCalibration,
            PreparationRetryOrigin::None,
        ),
        (
            BrowserInterest::BackgroundRecognition,
            PreparationRetryOrigin::None,
        ),
        (
            BrowserInterest::VisibleDirectory,
            PreparationRetryOrigin::NativeExplicitRetry,
        ),
        (
            BrowserInterest::ExpandedDirectory,
            PreparationRetryOrigin::NativeExplicitRetry,
        ),
    ] {
        let mut requested = request(1);
        requested.scheduling_class = class;
        requested.native_retry_origin = origin;
        assert!(
            h.driver
                .prepare(requested, h.driver.new_stop_handle(OperationId(1)))
                .await
                .is_err()
        );
    }
    assert!(requests(&h.runtime).is_empty());
    assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn hd7_activation_does_not_enumerate_unstarted_placeholder_leases() {
    let (runtime, mut browser, _) = browser(
        vec![opened(), batch(&["a"], 0), opened(), batch(&["b"], 0)],
        false,
        BrowserInterest::VisibleDirectory,
    );
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 0);
    let original = directory();
    let receipt = browser.command(
        &original.owner,
        Command::Observe(Box::new(BrowserObserveRequest {
            request_sequence: 2,
            existing: None,
            root: original.root,
            directory: BrowserDirectoryRef::Root,
            interest: BrowserInterest::ForegroundDirect,
            activation: BrowserActivationIntent::ActivateForBrowsing,
            query: BrowserQuery {
                sort: BrowserSort::SourceOrder,
                name_filter: None,
            },
            freshness: BrowserFreshnessDemand::Reconcile,
            window_rows: 10,
            pins: BrowserPins {
                focus: None,
                selected: vec![],
                expanded: vec![],
                range: None,
            },
        })),
    );
    assert!(matches!(
        receipt,
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Observed { .. },
            ..
        }
    ));
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    assert_eq!(requests(&runtime).len(), 1);
    runtime.clock.advance(300_000);
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 2);
    assert_eq!(requests(&runtime).len(), 2);
    assert_eq!(
        requests(&runtime)[1].scheduling_class,
        BrowserInterest::VisibleDirectory
    );
}

#[tokio::test]
async fn hd7_late_vault_lock_hint_cannot_arm_an_untouched_placeholder() {
    let (runtime, mut browser, _) = browser(
        vec![opened(), batch(&["a"], 0), opened(), batch(&["b"], 0)],
        false,
        BrowserInterest::VisibleDirectory,
    );
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 0);
    let original = directory();
    let receipt = browser.command(
        &original.owner,
        Command::Observe(Box::new(BrowserObserveRequest {
            request_sequence: 2,
            existing: None,
            root: original.root,
            directory: BrowserDirectoryRef::Root,
            interest: BrowserInterest::ForegroundDirect,
            activation: BrowserActivationIntent::ActivateForBrowsing,
            query: BrowserQuery {
                sort: BrowserSort::SourceOrder,
                name_filter: None,
            },
            freshness: BrowserFreshnessDemand::Reconcile,
            window_rows: 10,
            pins: BrowserPins {
                focus: None,
                selected: vec![],
                expanded: vec![],
                range: None,
            },
        })),
    );
    assert!(matches!(
        receipt,
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Observed { .. },
            ..
        }
    ));
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    assert_eq!(requests(&runtime).len(), 1);
    // The authoritative vault is already unlocked. A delayed lock notification
    // is only a hint and must not qualify a never-admitted placeholder.
    browser.credentials_locked();
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    assert_eq!(requests(&runtime).len(), 1);
    runtime.clock.advance(300_000);
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 2);
    assert_eq!(requests(&runtime).len(), 2);
    assert_eq!(
        requests(&runtime)[1].scheduling_class,
        BrowserInterest::VisibleDirectory
    );
}

#[tokio::test]
async fn hd7_first_credential_refusal_keeps_real_admitted_history_for_unlock_recovery() {
    let (runtime, mut browser, _) = browser(
        vec![opened(), batch(&["a"], 0)],
        true,
        BrowserInterest::VisibleDirectory,
    );
    runtime
        .fixture
        .logins
        .lock()
        .unwrap()
        .push_back(Login::Fail(AcquisitionError::CredentialUnavailable));
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    assert_eq!(requests(&runtime).len(), 1);
    // Unlike an untouched placeholder, this scope entered the original paid
    // queue and actually reached credential preparation before it failed.
    // Advance only the finite peer's existing synthetic acquisition budget;
    // this is still before the production 300 s calibration floor.
    runtime.clock.advance(60_000);
    browser.credentials_available();
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 2);
    assert_eq!(requests(&runtime).len(), 2);
    assert_eq!(
        requests(&runtime)[1].scheduling_class,
        BrowserInterest::VisibleDirectory
    );
    assert_eq!(
        requests(&runtime)[1].native_retry_origin,
        PreparationRetryOrigin::None
    );
}

#[test]
fn hd7_actual_pass_history_survives_partial_failure_and_clears_on_capability_change() {
    use crate::workspace_browser::projection::Projection;
    use crate::workspace_browser::reconcile::Reconcile;
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let directory = directory();
    let projection = Projection::new(directory.clone(), policy);
    let mut reconcile = Reconcile::new(policy);
    assert_eq!(reconcile.enumeration, None);
    reconcile
        .begin(
            EnumerationPass {
                id: PassId(17),
                view: BrowserViewRef {
                    lease: BrowserLeaseId("fixture-history".into()),
                    epoch: 1,
                },
                directory,
                query: BrowserQuery {
                    sort: BrowserSort::SourceOrder,
                    name_filter: None,
                },
                capability_epoch: CapabilityEpoch(1),
                baseline_cut: NativeObservationSequence(0),
                scope: NativeScope::Directory,
            },
            &projection,
        )
        .unwrap();
    assert_eq!(reconcile.enumeration, Some(PassId(17)));
    reconcile.partial(BrowserLimitReason::Authorization, true, Tick(0));
    assert!(reconcile.pass.is_none());
    assert!(reconcile.applied.is_none());
    assert_eq!(reconcile.enumeration, Some(PassId(17)));
    reconcile.capability_changed();
    assert_eq!(reconcile.enumeration, None);
    assert!(reconcile.pass.is_none());
    assert!(reconcile.applied.is_none());
}

#[tokio::test]
async fn hd7_explicit_retry_without_original_native_budget_keeps_authentication_veto() {
    let (runtime, mut browser, view) = browser(vec![], true, BrowserInterest::VisibleDirectory);
    runtime
        .fixture
        .logins
        .lock()
        .unwrap()
        .push_back(Login::Fail(AcquisitionError::Preauthentication));
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    let original = directory();
    browser.command(
        &original.owner,
        Command::Observe(Box::new(BrowserObserveRequest {
            request_sequence: 2,
            existing: Some(view),
            root: original.root,
            directory: BrowserDirectoryRef::ExistingObservation,
            interest: BrowserInterest::ForegroundDirect,
            activation: BrowserActivationIntent::PreserveActivation,
            query: BrowserQuery {
                sort: BrowserSort::SourceOrder,
                name_filter: None,
            },
            freshness: BrowserFreshnessDemand::ExplicitRetry,
            window_rows: 10,
            pins: BrowserPins {
                focus: None,
                selected: vec![],
                expanded: vec![],
                range: None,
            },
        })),
    );
    pump(&mut browser).await;
    assert_eq!(runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    assert_eq!(
        requests(&runtime).len(),
        1,
        "a synthetic Driver has no original native budget to reconsider"
    );
    assert!(runtime.fixture.calls.lock().unwrap().is_empty());
}
