//! PS-A regressions for WP-P C1/C6 and the shared-rate freeze (F6).
use super::*;

#[test]
fn credential_deadline_preserves_the_last_foreground_reserve() {
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(s) = &mut policy.scheduler {
        s.credential_acquisitions_per_binding = 1;
    }
    let scheduler = Scheduler::new(Policy::resolve(&policy).unwrap(), Tick(0));
    let account = Account::directory(&directory(), None, PassId(1));
    assert_eq!(
        scheduler.s3_acquisition_deadline(&account, BrowserInterest::VisibleDirectory, Tick(1)),
        None
    );
    assert!(!scheduler.s3_acquisition_ready(&account, BrowserInterest::VisibleDirectory, Tick(1)));
    assert_eq!(
        scheduler.s3_acquisition_deadline(&account, BrowserInterest::ForegroundDirect, Tick(1)),
        Some(Tick(1))
    );
}

#[tokio::test]
async fn terminal_with_an_outstanding_ticket_uses_the_retirement_retry_floor() {
    let driver = fake(true);
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 30).await;
    let request = driver.requests.lock().unwrap()[0].clone();
    let slice = Prepared {
        request,
        started_at: Tick(0),
        generation: None,
        grant: (),
        reservations: Box::new(Empty),
        preparation_cost: WorkCost::default(),
    }
    .into_operation()
    .unwrap()
    .slice;
    let ticket = browser.authority.admit_request(&slice, intent()).unwrap();
    driver.blocked.store(false, Ordering::SeqCst);
    driver.gate.notify_one();
    pump(&mut browser, 100).await;
    assert_eq!(
        browser.stats().running,
        1,
        "terminal cannot retire an outstanding dispatch"
    );
    let now = driver.clock.now();
    assert_eq!(
        browser.next_deadline(),
        Some(super::super::policy::after(
            now,
            super::super::policy::local::IDLE_PUMP_INTERVAL
        )),
        "joined but quarantined work must not spin on a ready deadline"
    );
    browser.authority.complete_request(
        ticket,
        RequestOutcome {
            completed_at: now,
            result: Ok(()),
            cost: WorkCost::default(),
        },
    );
    browser.poll().unwrap();
    assert_eq!(
        browser.stats().running,
        0,
        "actual ticket release permits retirement"
    );
}

/// Port of the WP-P review's F6 draft: the shared rate really does refuse
/// refills. Neither those refusals nor shorter refills may freeze either
/// directory. No increase to the shared request allowance is needed.
#[test]
fn wpp_review_two_dirty_ceiling_directories_fit_the_shared_calibration_rate() {
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    for entries_per_refill in [315, 79] {
        let scheduler = Scheduler::new(policy, Tick(0));
        let a = directory();
        let mut b = directory();
        b.locator = b"/root/other".to_vec();
        let mut states = [Reconcile::new(policy), Reconcile::new(policy)];
        let directories = [a, b];
        let refills = super::super::contract::baseline::LOCAL_SCANNED_PER_DIRECTORY
            .div_ceil(entries_per_refill);
        let rescans =
            policy.scheduler.rate_interval.as_millis() / policy.local_dirty_interval().as_millis();
        let mut refused = 0;
        for round in 0..rescans {
            for (index, (state, directory)) in states.iter_mut().zip(&directories).enumerate() {
                let pass_id = round as u64 * 2 + index as u64 + 1;
                let projection = Projection::new(directory.clone(), policy);
                state
                    .begin(pass(directory, pass_id, 0), &projection)
                    .unwrap();
                let account = Account::directory(directory, None, PassId(pass_id));
                for _ in 0..refills {
                    if scheduler
                        .admit_rate(
                            &account,
                            BrowserInterest::BackgroundCalibration,
                            false,
                            Tick(1),
                        )
                        .is_err()
                    {
                        refused += 1;
                        state.partial(BrowserLimitReason::Requests, true, Tick(1));
                        state.finished_slice(WorkCost::default(), true);
                        break;
                    }
                    state.batch(
                        &evidence(directory, 0, 1),
                        &NativeScope::Directory,
                        entries_per_refill,
                        OmissionCounts::default(),
                    );
                }
                assert!(
                    state.can_restart(Tick(1), false),
                    "shared-rate refusal froze directory {index}, refill {entries_per_refill}: {:?}",
                    state.coverage.progress
                );
            }
        }
        assert!(refused > 0, "exercise the shared-window refusal");
    }
}

#[test]
fn completed_traversal_starts_a_new_progress_peak_for_each_dirty_rescan() {
    let policy = Policy::resolve(&fixture_policy()).unwrap();
    let directory = directory();
    let mut projection = Projection::new(directory.clone(), policy);
    let mut state = Reconcile::new(policy);
    // Failed attempts before the first End must not poison later dirty passes.
    state.begin(pass(&directory, 1, 0), &projection).unwrap();
    state.batch(
        &evidence(&directory, 0, 1),
        &NativeScope::Directory,
        3,
        OmissionCounts::default(),
    );
    state.partial(BrowserLimitReason::Deadline, true, Tick(1));
    state.finished_slice(WorkCost::default(), true);
    state.begin(pass(&directory, 2, 0), &projection).unwrap();
    state
        .end(
            end(&directory, 2, CompletenessBasis::ServerReported),
            &mut projection,
            &traits(),
            Tick(2),
        )
        .unwrap();
    state.begin(pass(&directory, 3, 0), &projection).unwrap();
    state.batch(
        &evidence(&directory, 2, 3),
        &NativeScope::Directory,
        2,
        OmissionCounts::default(),
    );
    state.partial(BrowserLimitReason::Deadline, true, Tick(3));
    state.finished_slice(WorkCost::default(), true);
    assert!(state.can_restart(Tick(3), false));
    state.begin(pass(&directory, 4, 0), &projection).unwrap();
    state.batch(
        &evidence(&directory, 3, 4),
        &NativeScope::Directory,
        3,
        OmissionCounts::default(),
    );
    state.partial(BrowserLimitReason::Deadline, true, Tick(4));
    state.finished_slice(WorkCost::default(), true);
    assert!(
        state.can_restart(Tick(4), false),
        "a new high-water mark is progress"
    );
    // The finite no-progress rule remains: repeating that prefix still stops.
    for id in 5..=6 {
        state.begin(pass(&directory, id, 0), &projection).unwrap();
        state.batch(
            &evidence(&directory, id - 1, id),
            &NativeScope::Directory,
            3,
            OmissionCounts::default(),
        );
        state.partial(BrowserLimitReason::Deadline, true, Tick(id));
        state.finished_slice(WorkCost::default(), true);
    }
    assert!(!state.can_restart(Tick(1000), false));
}

#[tokio::test]
async fn explicit_retry_immediately_requalifies_a_limited_local_directory() {
    let driver = fake(false);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(slice) = &mut policy.slice {
        slice.entries = 1;
    }
    let mut browser =
        StorageBrowser::new(Arc::new(driver.clone()), driver.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    let mut root = registration(1, true);
    root.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
    browser.register_root(root).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    assert!(matches!(
        browser.view(&owner(1), &view).unwrap().1.coverage.progress,
        BrowserProgress::CoverageLimited { .. }
    ));
    let before = driver.prepares.load(Ordering::SeqCst);
    let Command::Observe(mut request) = observe(2) else {
        unreachable!()
    };
    request.existing = Some(view.clone());
    request.directory = BrowserDirectoryRef::ExistingObservation;
    request.freshness = BrowserFreshnessDemand::ExplicitRetry;
    observed(browser.command(&owner(1), Command::Observe(request)));
    pump(&mut browser, 100).await;
    assert_eq!(
        driver.prepares.load(Ordering::SeqCst),
        before + 1,
        "explicit retry cannot wait for requalification_at"
    );
    assert_eq!(
        driver
            .requests
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .scheduling_class,
        BrowserInterest::ForegroundDirect
    );
}

#[tokio::test]
async fn deferred_explicit_local_refresh_keeps_the_foreground_class() {
    for limited in [false, true] {
        let driver = fake(true);
        let mut policy = fixture_policy();
        if limited && let PolicyValue::Decided(slice) = &mut policy.slice {
            slice.entries = 1;
        }
        let mut browser =
            StorageBrowser::new(Arc::new(driver.clone()), driver.clock.clone(), policy).unwrap();
        browser.register_owner(owner(1)).unwrap();
        browser.register_root(registration(1, true)).unwrap();
        let view = observed(browser.command(&owner(1), observe(1)));
        pump(&mut browser, 20).await;
        let Command::Observe(mut request) = observe(2) else {
            unreachable!()
        };
        request.existing = Some(view.clone());
        request.directory = BrowserDirectoryRef::ExistingObservation;
        request.freshness = BrowserFreshnessDemand::ExplicitRetry;
        observed(browser.command(&owner(1), Command::Observe(request)));
        let Command::Observe(mut cached) = observe(3) else {
            unreachable!()
        };
        cached.existing = Some(view.clone());
        cached.directory = BrowserDirectoryRef::ExistingObservation;
        cached.interest = BrowserInterest::VisibleDirectory;
        cached.freshness = BrowserFreshnessDemand::CachedAllowed;
        observed(browser.command(&owner(1), Command::Observe(cached)));
        driver.blocked.store(false, Ordering::SeqCst);
        driver.gate.notify_one();
        pump(&mut browser, 150).await;
        let requests = driver.requests.lock().unwrap();
        assert_eq!(
            requests.len(),
            2,
            "{:?}; {:?}",
            browser.stats(),
            browser.view(&owner(1), &view).unwrap().1.coverage
        );
        assert_eq!(
            requests[1].scheduling_class,
            BrowserInterest::ForegroundDirect
        );
    }
}

#[tokio::test]
async fn explicit_refresh_promotes_pending_background_work_without_waiting_for_its_rate_window() {
    let driver = fake(false);
    let policy = fixture_policy();
    let resolved = Policy::resolve(&policy).unwrap();
    let mut browser =
        StorageBrowser::new(Arc::new(driver.clone()), driver.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    let mut root = registration(1, true);
    root.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
    browser.register_root(root).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    let directory = browser.view(&owner(1), &view).unwrap().0.directory.clone();
    let account = Account::directory(&directory, None, PassId(999));
    for _ in 0..resolved
        .scheduler
        .background_calibration
        .requests_per_interval
    {
        browser
            .scheduler
            .admit_rate(
                &account,
                BrowserInterest::BackgroundCalibration,
                false,
                driver.clock.now(),
            )
            .unwrap();
    }
    browser.invalidate(SourceInvalidation {
        directory,
        scope: NativeScope::Directory,
        extent: HintInvalidationExtent::Directory,
        reason: InvalidationReason::Changed,
        checkpoint: SourceCheckpoint::None,
    });
    pump(&mut browser, 20).await;
    assert_eq!(
        driver.prepares.load(Ordering::SeqCst),
        1,
        "background work waits in the scheduler"
    );
    let Command::Observe(mut request) = observe(2) else {
        unreachable!()
    };
    request.existing = Some(view);
    request.directory = BrowserDirectoryRef::ExistingObservation;
    request.freshness = BrowserFreshnessDemand::ExplicitRetry;
    observed(browser.command(&owner(1), Command::Observe(request)));
    pump(&mut browser, 100).await;
    let requests = driver.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[1].scheduling_class,
        BrowserInterest::ForegroundDirect
    );
}

#[tokio::test]
async fn shared_rate_refusal_backs_off_without_progress_loss_and_recovers() {
    let driver = fake(false);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(s) = &mut policy.scheduler {
        s.background_calibration.requests_per_interval = 4;
    }
    let mut browser =
        StorageBrowser::new(Arc::new(driver.clone()), driver.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    let mut root = registration(1, true);
    root.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
    browser.register_root(root).unwrap();
    let views = [
        observed(browser.command(&owner(1), observe(1))),
        observed(browser.command(&owner(1), observe(2))),
    ];
    pump(&mut browser, 200).await;
    for view in &views {
        assert!(matches!(
            browser.view(&owner(1), view).unwrap().1.coverage.traversal,
            BrowserTraversal::CompletedTraversal { .. }
        ));
    }
    let invalidate = |browser: &mut StorageBrowser<Arc<Fake>>| {
        for view in &views {
            let directory = browser.view(&owner(1), view).unwrap().0.directory.clone();
            browser.invalidate(SourceInvalidation {
                directory,
                scope: NativeScope::Directory,
                extent: HintInvalidationExtent::Directory,
                reason: InvalidationReason::Changed,
                checkpoint: SourceCheckpoint::None,
            });
        }
    };
    invalidate(&mut browser);
    pump(&mut browser, 200).await;
    assert!(views.iter().any(|v| matches!(
        browser.view(&owner(1), v).unwrap().1.coverage.traversal,
        BrowserTraversal::Partial {
            reason: BrowserLimitReason::Requests,
            ..
        }
    )));
    for _ in 0..3 {
        let before = driver.prepares.load(Ordering::SeqCst);
        let waiting = views
            .iter()
            .filter_map(|view| {
                let state = browser.view(&owner(1), view).unwrap().1;
                matches!(
                    state.coverage.traversal,
                    BrowserTraversal::Partial {
                        reason: BrowserLimitReason::Requests,
                        ..
                    }
                )
                .then_some((view, state.enumeration))
            })
            .collect::<Vec<_>>();
        invalidate(&mut browser);
        pump(&mut browser, 200).await;
        assert_eq!(
            driver.prepares.load(Ordering::SeqCst),
            before,
            "hint cannot bypass rate_interval"
        );
        for (view, enumeration) in waiting {
            assert_eq!(
                browser.view(&owner(1), view).unwrap().1.enumeration,
                enumeration,
                "rate refusal must defer the new Pass, including during hint floods"
            );
        }
        for view in &views {
            assert_eq!(
                browser.view(&owner(1), view).unwrap().1.coverage.progress,
                BrowserProgress::Available
            );
        }
        driver.clock.set(driver.clock.now().0 + 100);
        pump(&mut browser, 200).await;
        assert!(
            driver.prepares.load(Ordering::SeqCst) > before,
            "new rate window restores work"
        );
    }
}

#[tokio::test]
async fn terminal_before_join_wakes_another_turn_for_live_and_retired_runners() {
    for retired in [false, true] {
        let driver = fake(false);
        let wake = Arc::new(tokio::sync::Notify::new());
        let mut browser = StorageBrowser::new(
            Arc::new(driver.clone()),
            driver.clock.clone(),
            fixture_policy(),
        )
        .unwrap();
        browser.set_wake(wake.clone());
        browser.register_owner(owner(1)).unwrap();
        browser.register_root(registration(1, true)).unwrap();
        let view = observed(browser.command(&owner(1), observe(1)));
        browser.poll().unwrap();
        let release = browser.test_hold_runner_exit(&owner(1), &view);
        if retired {
            browser.retire_owner(&owner(1));
        }
        pump(&mut browser, 100).await;
        assert_eq!(
            browser.stats().running,
            1,
            "terminal is held behind the exit gate"
        );
        while tokio::time::timeout(Duration::from_millis(1), wake.notified())
            .await
            .is_ok()
        {}
        browser.poll().unwrap();
        tokio::time::timeout(Duration::from_millis(20), wake.notified())
            .await
            .expect("F8: consumed terminal must self-wake while join is pending");
        release.send(()).unwrap();
        pump(&mut browser, 100).await;
        assert_eq!(browser.stats().running, 0);
    }
}

#[tokio::test]
async fn limited_automatic_calibration_sleeps_until_requalification() {
    let driver = fake(false);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(slice) = &mut policy.slice {
        slice.entries = 1;
    }
    let resolved = Policy::resolve(&policy).unwrap();
    let mut browser =
        StorageBrowser::new(Arc::new(driver.clone()), driver.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    let mut root = registration(1, true);
    root.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
    browser.register_root(root).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    let due = browser.view(&owner(1), &view).unwrap().1.requalification_at;
    assert_eq!(browser.next_deadline(), Some(due));
    driver.clock.set(due.0 - 1);
    pump(&mut browser, 100).await;
    assert_eq!(driver.prepares.load(Ordering::SeqCst), 1);
    assert_eq!(browser.next_deadline(), Some(due));
    driver.clock.set(due.0);
    pump(&mut browser, 100).await;
    assert_eq!(driver.prepares.load(Ordering::SeqCst), 2);
    assert_eq!(
        resolved.calibration.limited_scope_requalification_interval,
        Duration::from_millis(1000)
    );
}

#[tokio::test]
async fn local_watch_catching_up_and_tracking_use_slow_fallback_but_polling_stays_fast() {
    for interest in [
        BrowserInterest::VisibleDirectory,
        BrowserInterest::ExpandedDirectory,
        BrowserInterest::BackgroundCalibration,
    ] {
        for (reason, pending, watching) in [
            (None, true, true),
            (None, false, true),
            (
                Some(BrowserQualificationReason::LocalWatchUnavailablePolling),
                false,
                false,
            ),
            (
                Some(BrowserQualificationReason::LocalNetworkVolumePolling),
                false,
                false,
            ),
        ] {
            let driver = fake(false);
            let policy = BrowserPolicy::proposed_v1(PolicyEpoch(1));
            let resolved = Policy::resolve(&policy).unwrap();
            let mut browser =
                StorageBrowser::new(Arc::new(driver.clone()), driver.clock.clone(), policy)
                    .unwrap();
            browser.register_owner(owner(1)).unwrap();
            let mut root = registration(1, true);
            root.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
            browser.register_root(root).unwrap();
            browser.set_local_tracking(reason, pending, watching);
            let Command::Observe(mut request) = observe(1) else {
                unreachable!()
            };
            request.interest = interest;
            let view = observed(browser.command(&owner(1), Command::Observe(request)));
            pump(&mut browser, 100).await;
            let now = driver.clock.now();
            let interval = if watching {
                resolved.local_tracking_interval(interest)
            } else {
                resolved.calibration_interval(interest)
            };
            assert_eq!(
                browser.next_deadline(),
                Some(super::super::policy::after(now, interval))
            );
            if watching {
                browser.set_local_tracking(
                    Some(BrowserQualificationReason::LocalWatchUnavailablePolling),
                    false,
                    false,
                );
                assert_eq!(
                    browser.next_deadline(),
                    Some(super::super::policy::after(
                        now,
                        resolved.calibration_interval(interest)
                    ))
                );
            }
            assert!(matches!(
                browser.view(&owner(1), &view).unwrap().1.coverage.traversal,
                BrowserTraversal::CompletedTraversal { .. }
            ));
        }
    }
}

#[tokio::test]
async fn recognition_deadline_tracks_candidates_and_the_shared_rate_window() {
    let driver = fake(false);
    driver.directories.store(true, Ordering::SeqCst);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(s) = &mut policy.scheduler {
        s.background_recognition.requests_per_interval = 3;
    }
    let mut browser =
        StorageBrowser::new(Arc::new(driver.clone()), driver.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    assert_eq!(
        browser.recognition_deadline(&owner(1), &view),
        Some(driver.clock.now())
    );
    for _ in 0..2 {
        let work = browser.next_recognition(&owner(1), &view).unwrap().unwrap();
        browser
            .commit_recognition(&owner(1), &work, BrowserRecognition::NotTarget)
            .unwrap();
    }
    // The existing dispatch gate also needs rate room after the debit.
    assert!(
        browser
            .next_recognition(&owner(1), &view)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        browser.recognition_deadline(&owner(1), &view),
        Some(Tick(100))
    );
    driver.clock.set(100);
    let work = browser.next_recognition(&owner(1), &view).unwrap().unwrap();
    browser
        .commit_recognition(&owner(1), &work, BrowserRecognition::NotTarget)
        .unwrap();
    assert_eq!(browser.recognition_deadline(&owner(1), &view), None);
    assert_eq!(
        browser.next_deadline(),
        None,
        "a settled manual lease has no timer work"
    );
}
