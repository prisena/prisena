//! PS-A regressions for WP-P C1/C6 and the shared-rate freeze (F6).
use super::*;
use std::sync::Mutex;

#[tokio::test]
async fn ps_e_round2_failed_publish_fences_single_and_batched_recognition() {
    let driver = fake(false);
    driver.directories.store(true, Ordering::SeqCst);
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    let first = browser.next_recognition(&owner(1), &view).unwrap().unwrap();
    browser
        .commit_recognition(&owner(1), &first, BrowserRecognition::NotTarget)
        .unwrap();
    assert!(browser.test_publish_view(&owner(1), &view, true).is_err());
    let prepared = browser.test_recognition_cache_work();
    assert!(
        browser
            .next_recognition(&owner(1), &view)
            .unwrap()
            .is_none()
    );
    let step = browser
        .next_recognition_in_batch(
            &owner(1),
            &first,
            std::slice::from_ref(&first.entry.display),
        )
        .unwrap();
    assert!(
        step.work.is_none() && !step.progressed,
        "a failed publication must fence batches before stale slots can be rebuilt"
    );
    assert_eq!(browser.test_recognition_cache_work(), prepared);
    browser.test_publish_view(&owner(1), &view, false).unwrap();
    let step = browser
        .next_recognition_in_batch(
            &owner(1),
            &first,
            std::slice::from_ref(&first.entry.display),
        )
        .unwrap();
    assert!(
        step.work.is_some(),
        "successful publication reopens batch admission"
    );
    drop(step);
    drop(first);
    assert!(
        browser
            .next_recognition(&owner(1), &view)
            .unwrap()
            .is_some(),
        "successful publication reopens single admission"
    );
}

#[tokio::test]
async fn ps_e_round2_ineligible_unknown_pins_and_rows_do_no_deadline_scans() {
    let driver = fake(false);
    driver.directories.store(true, Ordering::SeqCst);
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    let projection = browser.test_projection_mut(&owner(1), &view);
    assert_eq!(projection.rows.len(), 3);
    // Retained deletion and capability-uncertain states, neither eligible.
    projection.rows[0].pinned = true;
    projection.rows[0].visible = false;
    projection.rows[1].uncertain = true;
    projection.rows[2].wire.recognition = BrowserRecognition::NotTarget;
    browser.test_publish_view(&owner(1), &view, false).unwrap();
    let before = browser.test_recognition_fallback_scans();
    for _ in 0..100 {
        browser.poll().unwrap();
        assert_eq!(browser.recognition_deadline(&owner(1), &view), None);
    }
    assert_eq!(browser.test_recognition_fallback_scans(), before);
    browser.test_projection_mut(&owner(1), &view).rows[1].uncertain = false;
    browser.test_publish_view(&owner(1), &view, false).unwrap();
    assert!(browser.recognition_deadline(&owner(1), &view).is_some());
}

#[tokio::test]
async fn ps_e_round2_retirement_stays_visible_during_concurrent_collection() {
    struct HeldInspection {
        calls: AtomicUsize,
        live: Arc<AtomicBool>,
        entered: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
        release: Mutex<std::sync::mpsc::Receiver<()>>,
    }
    impl RetainedOwnership for HeldInspection {
        fn live_resources(&self) -> LiveResources {
            if self.calls.fetch_add(1, Ordering::SeqCst) == 1 {
                self.entered
                    .lock()
                    .unwrap()
                    .take()
                    .unwrap()
                    .send(())
                    .unwrap();
                let _ = self.release.lock().unwrap().recv();
            }
            LiveResources {
                bytes: u64::from(self.live.load(Ordering::SeqCst)),
                ..LiveResources::default()
            }
        }
    }
    let scheduler = Scheduler::new(Policy::resolve(&fixture_policy()).unwrap(), Tick(0));
    let baseline = scheduler.usage();
    let payment = scheduler
        .reserve(
            Account::observation(&directory(), None),
            LiveResources {
                bytes: 1,
                ..LiveResources::default()
            },
        )
        .unwrap();
    let live = Arc::new(AtomicBool::new(true));
    let (entered, inspecting) = tokio::sync::oneshot::channel();
    let (release, gate) = std::sync::mpsc::channel();
    scheduler.retain_until_released(
        payment,
        Box::new(HeldInspection {
            calls: AtomicUsize::new(0),
            live: live.clone(),
            entered: Mutex::new(Some(entered)),
            release: Mutex::new(gate),
        }),
        ResourceSettlement::TransferredToObservation,
    );
    let worker = scheduler.clone();
    let collector = std::thread::spawn(move || worker.collect_retired());
    tokio::time::timeout(Duration::from_secs(120), inspecting)
        .await
        .unwrap()
        .unwrap();
    let pending = scheduler.retirement_wait(owner(1).window);
    let deadline = scheduler.retirement_deadline(Tick(0), |window| window == owner(1).window);
    let peer_deadline = scheduler.retirement_deadline(Tick(0), |window| window == owner(2).window);
    live.store(false, Ordering::SeqCst);
    release.send(()).unwrap();
    collector.join().unwrap();
    assert_eq!(
        pending,
        super::super::scheduler::RetirementWait::Retry,
        "a peer collector must not hide a live zero-task retirement"
    );
    assert!(deadline.is_some());
    assert_eq!(peer_deadline, None);
    assert_eq!(
        scheduler.retirement_wait(owner(1).window),
        super::super::scheduler::RetirementWait::Complete
    );
    assert_eq!(scheduler.usage(), baseline);
}

#[tokio::test]
async fn ps_e_settled_recognition_deadlines_do_no_fallback_scans() {
    let driver = fake(false);
    driver.directories.store(true, Ordering::SeqCst);
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    // Exercise the same deadline/admission interface as an installed recognizer.
    while let Some(work) = browser.next_recognition(&owner(1), &view).unwrap() {
        browser
            .commit_recognition(&owner(1), &work, BrowserRecognition::NotTarget)
            .unwrap();
    }
    let before = browser.test_recognition_fallback_scans();
    for _ in 0..100 {
        browser.poll().unwrap();
        assert_eq!(browser.recognition_deadline(&owner(1), &view), None);
    }
    assert_eq!(
        browser.test_recognition_fallback_scans(),
        before,
        "settled windows and pins must not trigger resident lookups on idle turns"
    );
    browser.set_recognition_rules([1; 32]).unwrap();
    assert!(browser.recognition_deadline(&owner(1), &view).is_some());
}

#[tokio::test]
async fn ps_c_publish_without_recognizer_does_no_recognition_slot_work() {
    let driver = fake(false);
    driver.directories.store(true, Ordering::SeqCst);
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    assert_eq!(
        browser.test_recognition_cache_work(),
        0,
        "publish without a recognition consumer must not scan/hash resident rows for slots"
    );
    let work = browser.next_recognition(&owner(1), &view).unwrap().unwrap();
    let prepared = browser.test_recognition_cache_work();
    assert!(
        prepared > 0,
        "actual recognition lazily builds its checked slots"
    );
    browser
        .commit_recognition(&owner(1), &work, BrowserRecognition::NotTarget)
        .unwrap();
    drop(work);
    pump(&mut browser, 100).await;
    assert_eq!(
        browser.test_recognition_cache_work(),
        prepared,
        "later publication alone must not rebuild the recognition slots"
    );
}

#[tokio::test]
async fn ps_c_directory_quote_tracks_compiled_budget_and_fences_changed_prices() {
    let driver = fake(false);
    driver.directories.store(true, Ordering::SeqCst);
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    browser.set_recognition_marker_fds(1).unwrap();
    let first = browser.next_recognition(&owner(1), &view).unwrap().unwrap();
    assert_eq!(browser.scheduler.usage().file_descriptors, 7);
    browser.set_recognition_marker_fds(2).unwrap();
    assert!(matches!(
        browser.next_recognition_in_batch(
            &owner(1),
            &first,
            std::slice::from_ref(&first.entry.display)
        ),
        Err(BrowserCommandRefusal::StaleDirectoryBinding)
    ));
    drop(first);
    let next = browser.next_recognition(&owner(1), &view).unwrap().unwrap();
    assert_eq!(browser.scheduler.usage().file_descriptors, 8);
    drop(next);
    assert!(browser.set_recognition_marker_fds(17).is_err());
}

#[tokio::test]
async fn psa_round2_widened_or_replaced_query_has_no_completed_scope_exemption() {
    for filter in [None, Some("other".to_owned())] {
        let driver = fake(false);
        driver.relative_deadline.store(true, Ordering::SeqCst);
        let mut policy = fixture_policy();
        if let PolicyValue::Decided(c) = &mut policy.calibration {
            c.restart_cost.entries = 2;
        }
        let mut browser =
            StorageBrowser::new(Arc::new(driver.clone()), driver.clock.clone(), policy).unwrap();
        browser.register_owner(owner(1)).unwrap();
        let mut root = registration(1, true);
        root.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
        browser.register_root(root).unwrap();
        let Command::Observe(mut request) = observe(1) else {
            unreachable!()
        };
        request.query.name_filter = Some("name".into());
        let view = observed(browser.command(&owner(1), Command::Observe(request.clone())));
        pump(&mut browser, 100).await;
        assert!(matches!(
            browser.view(&owner(1), &view).unwrap().1.coverage.traversal,
            BrowserTraversal::CompletedTraversal { .. }
        ));
        *driver.forced_limit.lock().unwrap() = Some(BrowserLimitReason::Deadline);
        let directory = browser.view(&owner(1), &view).unwrap().0.directory.clone();
        browser.invalidate(SourceInvalidation {
            directory,
            scope: NativeScope::Directory,
            extent: HintInvalidationExtent::Directory,
            reason: InvalidationReason::Changed,
            checkpoint: SourceCheckpoint::None,
        });
        request.request_sequence = 2;
        request.existing = Some(view.clone());
        request.directory = BrowserDirectoryRef::ExistingObservation;
        request.query.name_filter = filter;
        let view = observed(browser.command(&owner(1), Command::Observe(request)));
        pump(&mut browser, 100).await;
        assert!(
            matches!(
                browser.view(&owner(1), &view).unwrap().1.coverage.progress,
                BrowserProgress::ProgressLimited { .. }
            ),
            "the new query's first interrupted prefix must consume its two-entry B07 cost budget"
        );
    }
}

struct OversizedFinish(Arc<AtomicBool>);
impl RetainedOwnership for OversizedFinish {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: if self.0.load(Ordering::SeqCst) {
                2_000_000
            } else {
                0
            },
            ..LiveResources::default()
        }
    }
}
#[tokio::test]
async fn psa_round2_local_shared_rate_keeps_a_resource_pause_and_its_backoff() {
    let driver = fake(false);
    let live = Arc::new(AtomicBool::new(true));
    *driver.finish_owner.lock().unwrap() = Some(Box::new(OversizedFinish(live.clone())));
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(s) = &mut policy.scheduler {
        s.foreground_direct.requests_per_interval = 1;
    }
    let mut browser =
        StorageBrowser::new(Arc::new(driver.clone()), driver.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    let mut root = registration(1, true);
    root.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
    browser.register_root(root).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    let due = browser.next_deadline();
    // Release the synthetic owner before asserting, including on the red run.
    live.store(false, Ordering::SeqCst);
    let mut pause = None;
    while let Some(event) = browser.next_event(&owner(1), &view).unwrap() {
        let status = match event.body {
            BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::Complete { window },
            } => Some(window.status),
            BrowserEventBody::Patch { patch } => Some(patch.status),
            BrowserEventBody::Status { status } => Some(status.state),
            _ => None,
        };
        if let Some(status) = status
            && let BrowserFreshnessState::Paused { issue } = status.freshness.state
        {
            pause = Some(issue.code);
        }
    }
    assert_eq!(pause, Some(BrowserErrorCode::Limit));
    assert_eq!(
        due,
        Some(Tick(driver.clock.now().0 + 1_000)),
        "ResourceCapacity retains its original 1 s backoff, rather than the fixture's 100 ms rate interval"
    );
    driver.clock.set(101);
    pump(&mut browser, 100).await;
    assert_eq!(driver.prepares.load(Ordering::SeqCst), 1);
}

fn remote_binding() -> BindingRevision {
    BindingRevision {
        connection: "remote".into(),
        revision: "revision".into(),
        binding: "binding".into(),
        endpoint: "endpoint".into(),
        trust_epoch: 1,
    }
}

#[tokio::test]
async fn review_receipt_confirmation_retains_the_foreground_gesture() {
    for endpoint in [
        EndpointKind::Sftp,
        EndpointKind::Ftps,
        EndpointKind::S3Compatible,
    ] {
        let (driver, mut browser, view) = remote_browser(endpoint, fixture_policy(), false);
        browser.defer_until_receipt(&owner(1), &view).unwrap();
        let Command::Observe(mut cached) = observe(2) else {
            unreachable!()
        };
        cached.existing = Some(view.clone());
        cached.directory = BrowserDirectoryRef::ExistingObservation;
        cached.interest = BrowserInterest::VisibleDirectory;
        cached.freshness = BrowserFreshnessDemand::CachedAllowed;
        observed(browser.command(&owner(1), Command::Observe(cached)));
        browser.receipt_delivered(&owner(1), &view).unwrap();
        pump(&mut browser, 100).await;
        let requests = driver.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(
            requests[0].scheduling_class,
            BrowserInterest::ForegroundDirect,
            "{endpoint:?}: cached interest cannot downgrade a receipt-held gesture"
        );
    }
}

#[tokio::test]
async fn review_bad_recognition_locator_is_progress_without_a_worker() {
    let driver = fake(false);
    driver.directories.store(true, Ordering::SeqCst);
    driver.reject_first_locator.store(true, Ordering::SeqCst);
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    let step = browser.recognition_step(&owner(1), &view).unwrap();
    assert!(step.progressed && step.work.is_none());
    assert!(
        browser
            .recognition_step(&owner(1), &view)
            .unwrap()
            .work
            .is_some(),
        "the next candidate needs no arbitrary one-second wait"
    );
}

#[tokio::test]
async fn ps_c_batch_bad_locator_is_progress_without_another_worker() {
    let driver = fake(false);
    driver.directories.store(true, Ordering::SeqCst);
    driver.reject_second_locator.store(true, Ordering::SeqCst);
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
    let mut sequence = 2;
    while let Some(event) = browser.next_event(&owner(1), &view).unwrap() {
        if matches!(
            event.body,
            BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::Complete { .. } | BrowserSnapshot::End { .. }
            } | BrowserEventBody::Patch { .. }
        ) {
            browser.command(
                &owner(1),
                Command::Ack(BrowserAckRequest {
                    request_sequence: sequence,
                    view: view.clone(),
                    sequence: event.sequence,
                }),
            );
            sequence += 1;
        }
    }
    let first = browser.next_recognition(&owner(1), &view).unwrap().unwrap();
    let completed = vec![first.entry.display.clone()];
    let tasks = browser.scheduler.usage().tasks;
    let excluded = browser
        .next_recognition_in_batch(&owner(1), &first, &completed)
        .unwrap();
    assert!(excluded.progressed && excluded.work.is_none());
    assert!(
        browser.next_event(&owner(1), &view).unwrap().is_none(),
        "the exclusion waits for the batch's one publication"
    );
    let later = browser
        .next_recognition_in_batch(&owner(1), &first, &completed)
        .unwrap()
        .work
        .unwrap();
    assert_eq!(later.entry.native.key.name.bytes(), b"name-2");
    assert_eq!(
        browser.scheduler.usage().tasks,
        tasks,
        "no second worker reservation"
    );
    let account = Account::observation(&first.entry.directory, first.entry.binding.as_ref());
    assert_eq!(
        browser.scheduler.rate_ready_at(
            &account,
            BrowserInterest::BackgroundRecognition,
            driver.clock.now()
        ),
        Tick(100),
        "two reads and one exclusion each cost one token"
    );
    browser
        .commit_recognition_batch(
            &owner(1),
            vec![
                (first, BrowserRecognition::NotTarget),
                (later, BrowserRecognition::NotTarget),
            ],
            true,
        )
        .unwrap();
    let mut patches = 0;
    while let Some(event) = browser.next_event(&owner(1), &view).unwrap() {
        if let BrowserEventBody::Patch { patch } = event.body {
            patches += 1;
            assert_eq!(patch.upserts.len(), 3);
            assert!(
                patch.upserts.iter().any(|entry| matches!(
                    entry.recognition,
                    BrowserRecognition::Unavailable { .. }
                ))
            );
        }
    }
    assert_eq!(patches, 1);
}

#[tokio::test]
async fn ps_c_changed_first_row_does_not_cancel_unchanged_siblings() {
    let driver = fake(false);
    driver.directories.store(true, Ordering::SeqCst);
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    let mut first = browser.next_recognition(&owner(1), &view).unwrap().unwrap();
    let first_id = first.entry.display.clone();
    // Differ the retained first-row snapshot from the current observation;
    // its directory/lease/binding/epoch still exactly match.
    first.entry.native.size = Some(999);
    let sibling = browser
        .next_recognition_in_batch(&owner(1), &first, std::slice::from_ref(&first_id))
        .unwrap()
        .work
        .expect("row-local change must not cancel the directory batch");
    let sibling_id = sibling.entry.display.clone();
    browser
        .commit_recognition_batch(
            &owner(1),
            vec![
                (first, BrowserRecognition::NotTarget),
                (sibling, BrowserRecognition::NotTarget),
            ],
            false,
        )
        .unwrap();
    let projection = browser.view(&owner(1), &view).unwrap().0;
    assert_eq!(
        projection.by_id(&first_id).unwrap().wire.recognition,
        BrowserRecognition::Unknown
    );
    assert_eq!(
        projection.by_id(&sibling_id).unwrap().wire.recognition,
        BrowserRecognition::NotTarget
    );
}

#[tokio::test]
async fn ps_c_recognition_follows_window_order_before_off_window_pins() {
    let driver = fake(false);
    driver.directories.store(true, Ordering::SeqCst);
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    let pinned = browser.view(&owner(1), &view).unwrap().0.rows[0]
        .wire
        .display_id
        .clone();
    let Command::Observe(mut update) = observe(2) else {
        unreachable!()
    };
    update.existing = Some(view.clone());
    update.directory = BrowserDirectoryRef::ExistingObservation;
    update.window_rows = 1;
    update.query.name_filter = Some("name-2".into());
    update.pins.selected = vec![pinned];
    let view = observed(browser.command(&owner(1), Command::Observe(update)));
    let first = browser.next_recognition(&owner(1), &view).unwrap().unwrap();
    assert_eq!(first.entry.native.key.name.bytes(), b"name-2");
    let second = browser
        .next_recognition_in_batch(
            &owner(1),
            &first,
            std::slice::from_ref(&first.entry.display),
        )
        .unwrap()
        .work
        .expect("off-window pins remain eligible after the current window");
    assert_eq!(second.entry.native.key.name.bytes(), b"name-0");
}

#[tokio::test]
async fn ps_c_batch_last_token_runs_then_recovers_exactly_at_rate_end() {
    let driver = fake(false);
    driver.directories.store(true, Ordering::SeqCst);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(s) = &mut policy.scheduler {
        s.background_recognition.requests_per_interval = 2;
    }
    let mut browser =
        StorageBrowser::new(Arc::new(driver.clone()), driver.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    let first = browser.next_recognition(&owner(1), &view).unwrap().unwrap();
    let mut completed = vec![first.entry.display.clone()];
    let second = browser
        .next_recognition_in_batch(&owner(1), &first, &completed)
        .unwrap()
        .work
        .expect("the last token must produce a paid candidate");
    completed.push(second.entry.display.clone());
    let limited = browser
        .next_recognition_in_batch(&owner(1), &first, &completed)
        .unwrap();
    assert!(!limited.progressed && limited.work.is_none());
    assert_eq!(
        browser.recognition_deadline(&owner(1), &view),
        Some(Tick(100))
    );
    driver.clock.set(99);
    let limited = browser
        .next_recognition_in_batch(&owner(1), &first, &completed)
        .unwrap();
    assert!(!limited.progressed && limited.work.is_none());
    driver.clock.set(100);
    let third = browser
        .next_recognition_in_batch(&owner(1), &first, &completed)
        .unwrap()
        .work
        .expect("batch admission resumes at rate_end without another scheduler admission");
    browser
        .commit_recognition_batch(
            &owner(1),
            vec![
                (first, BrowserRecognition::NotTarget),
                (second, BrowserRecognition::NotTarget),
                (third, BrowserRecognition::NotTarget),
            ],
            false,
        )
        .unwrap();
    assert_eq!(browser.recognition_deadline(&owner(1), &view), None);
}

#[tokio::test]
async fn ps_c_witness_capacity_does_not_spend_the_last_recognition_token() {
    let driver = fake(false);
    driver.directories.store(true, Ordering::SeqCst);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(s) = &mut policy.scheduler {
        s.background_recognition.requests_per_interval = 1;
    }
    let resolved = Policy::resolve(&policy).unwrap();
    let mut browser =
        StorageBrowser::new(Arc::new(driver.clone()), driver.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    // Establish the lease's result quote, then start a fresh rate interval.
    let initial = browser.next_recognition(&owner(1), &view).unwrap().unwrap();
    let account = Account::observation(&initial.entry.directory, initial.entry.binding.as_ref());
    drop(initial);
    driver.clock.set(100);
    let (mut low, mut high) = (0, resolved.scheduler.per_root.bytes);
    while low < high {
        let next = low + (high - low).div_ceil(2);
        if browser
            .scheduler
            .reserve(
                account.clone(),
                LiveResources {
                    bytes: next,
                    ..Default::default()
                },
            )
            .is_ok()
        {
            low = next;
        } else {
            high = next - 1;
        }
    }
    let operation_bytes = resolved.probes.per_operation.bytes as u64;
    assert!(low > operation_bytes);
    let held = browser
        .scheduler
        .reserve(
            account.clone(),
            LiveResources {
                bytes: low - operation_bytes,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        browser.recognition_step(&owner(1), &view).is_err(),
        "the operation fits but its witness does not"
    );
    assert_eq!(
        browser.scheduler.rate_ready_at(
            &account,
            BrowserInterest::BackgroundRecognition,
            driver.clock.now()
        ),
        driver.clock.now(),
        "resource refusal must not consume the last token"
    );
    assert!(
        browser
            .view(&owner(1), &view)
            .unwrap()
            .0
            .rows
            .iter()
            .all(|row| row.wire.recognition == BrowserRecognition::Unknown)
    );
    drop(held);
    assert!(
        browser
            .recognition_step(&owner(1), &view)
            .unwrap()
            .work
            .is_some()
    );
    assert_eq!(
        browser.recognition_deadline(&owner(1), &view),
        Some(Tick(200))
    );
}

#[tokio::test]
async fn ps_c_last_shared_work_alias_wakes_a_queued_peer() {
    let driver = fake(false);
    driver.directories.store(true, Ordering::SeqCst);
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    let first = browser.next_recognition(&owner(1), &view).unwrap().unwrap();
    let completed = vec![first.entry.display.clone()];
    let second = browser
        .next_recognition_in_batch(&owner(1), &first, &completed)
        .unwrap()
        .work
        .unwrap();
    let held = browser
        .scheduler
        .reserve(
            Account::observation(&directory(), None),
            LiveResources {
                permits: browser.scheduler.policy().scheduler.process.permits - 1,
                ..Default::default()
            },
        )
        .unwrap();
    let mut peer = directory();
    peer.owner = owner(2);
    peer.root = BrowserRootId("peer-root".into());
    let wake = Arc::new(tokio::sync::Notify::new());
    browser.scheduler.register_wake(peer.owner.window, &wake);
    let queued = OperationId(9999);
    browser
        .scheduler
        .enqueue(
            queued,
            Account::observation(&peer, None),
            BrowserInterest::VisibleDirectory,
            LiveResources {
                permits: 1,
                ..Default::default()
            },
            driver.clock.now(),
        )
        .unwrap();
    assert!(
        browser
            .scheduler
            .next_for(driver.clock.now(), |id| id == queued)
            .unwrap()
            .is_none()
    );
    let available = wake.notified();
    tokio::pin!(available);
    available.as_mut().enable();
    drop(first);
    assert!(
        tokio::time::timeout(Duration::from_millis(1), available.as_mut())
            .await
            .is_err(),
        "one shared alias still retains the operation permit"
    );
    drop(second);
    tokio::time::timeout(Duration::from_millis(50), available)
        .await
        .expect("last-Drop must wake PS-A's queued peer after resources are available");
    assert!(
        browser
            .scheduler
            .next_for(driver.clock.now(), |id| id == queued)
            .unwrap()
            .is_some()
    );
    drop(held);
}

#[tokio::test]
async fn review_shared_resource_release_wakes_only_queued_windows() {
    let driver = fake(false);
    let policy = Policy::resolve(&fixture_policy()).unwrap();
    let scheduler = Scheduler::new(policy, Tick(0));
    let held = scheduler
        .reserve(
            Account::directory(&directory(), None, PassId(100)),
            LiveResources {
                permits: policy.scheduler.process.permits,
                ..LiveResources::default()
            },
        )
        .unwrap();
    let mut browser = StorageBrowser::with_scheduler(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        scheduler.clone(),
    )
    .unwrap();
    let mut idle =
        StorageBrowser::with_scheduler(Arc::new(driver.clone()), driver.clock.clone(), scheduler)
            .unwrap();
    let idle_wake = Arc::new(tokio::sync::Notify::new());
    idle.set_wake(idle_wake.clone());
    idle.register_owner(owner(3)).unwrap();
    let wake = Arc::new(tokio::sync::Notify::new());
    browser.set_wake(wake.clone());
    browser.register_owner(owner(2)).unwrap();
    browser.register_root(registration(2, true)).unwrap();
    observed(browser.command(&owner(2), observe(1)));
    browser.poll().unwrap();
    assert_eq!(driver.prepares.load(Ordering::SeqCst), 0);
    let available = wake.notified();
    tokio::pin!(available);
    available.as_mut().enable();
    drop(held);
    tokio::time::timeout(Duration::from_millis(50), available)
        .await
        .expect("a peer's real resource release wakes queued foreground work");
    pump(&mut browser, 100).await;
    assert_eq!(driver.prepares.load(Ordering::SeqCst), 1);
    assert!(
        tokio::time::timeout(Duration::from_millis(1), idle_wake.notified())
            .await
            .is_err(),
        "resource release does not wake an idle peer"
    );
}

struct RetainedFlag(Arc<AtomicBool>);
impl RetainedOwnership for RetainedFlag {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: u64::from(self.0.load(Ordering::SeqCst)),
            ..LiveResources::default()
        }
    }
}
#[tokio::test]
async fn review_peer_retained_owners_do_not_create_idle_retirement_timers() {
    let driver = fake(false);
    let scheduler = Scheduler::new(Policy::resolve(&fixture_policy()).unwrap(), Tick(0));
    let held = scheduler
        .reserve(
            Account::observation(&directory(), None),
            LiveResources {
                bytes: 1,
                ..LiveResources::default()
            },
        )
        .unwrap();
    let live = Arc::new(AtomicBool::new(true));
    scheduler.retain_until_released(
        held,
        Box::new(RetainedFlag(live.clone())),
        ResourceSettlement::Quarantined,
    );
    let mut browser = StorageBrowser::with_scheduler(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        scheduler.clone(),
    )
    .unwrap();
    browser.register_owner(owner(2)).unwrap();
    let deadline = browser.next_deadline();
    live.store(false, Ordering::SeqCst);
    scheduler.collect_retired();
    assert_eq!(
        deadline, None,
        "another Window's retained owner must not add a 1 Hz timer"
    );
}

#[tokio::test]
async fn review_failed_explicit_retry_keeps_the_limited_scope_and_automatic_fence() {
    let driver = fake(false);
    driver.relative_deadline.store(true, Ordering::SeqCst);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(s) = &mut policy.slice {
        s.entries = 1;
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
    let original = browser.view(&owner(1), &view).unwrap().1.coverage.clone();
    let directory = browser.view(&owner(1), &view).unwrap().0.directory.clone();
    for index in 0..resolved.scheduler.process.tasks {
        browser
            .scheduler
            .enqueue(
                OperationId(30_000 + u64::from(index)),
                Account::observation(&directory, None),
                BrowserInterest::VisibleDirectory,
                LiveResources::default(),
                driver.clock.now(),
            )
            .unwrap();
    }
    let Command::Observe(mut request) = observe(2) else {
        unreachable!()
    };
    request.existing = Some(view.clone());
    request.directory = BrowserDirectoryRef::ExistingObservation;
    request.freshness = BrowserFreshnessDemand::ExplicitRetry;
    observed(browser.command(&owner(1), Command::Observe(request)));
    assert_eq!(
        browser.view(&owner(1), &view).unwrap().1.coverage,
        original,
        "failed enqueue cannot clear or replace the limited traversal"
    );
    browser.scheduler.cancel(OperationId(30_000));
    driver.clock.set(100);
    pump(&mut browser, 100).await;
    assert_eq!(
        driver.prepares.load(Ordering::SeqCst),
        1,
        "a failed gesture cannot enable an early automatic retry"
    );
    assert!(
        driver
            .requests
            .lock()
            .unwrap()
            .iter()
            .all(|request| request.native_retry_origin == PreparationRetryOrigin::None)
    );
}

#[tokio::test]
async fn review_deferred_remote_explicit_retry_preserves_foreground_after_cached_interest() {
    for endpoint in [
        EndpointKind::Sftp,
        EndpointKind::Ftps,
        EndpointKind::S3Compatible,
    ] {
        let mut policy = fixture_policy();
        if let PolicyValue::Decided(s) = &mut policy.slice {
            s.entries = 1;
        }
        let (driver, mut browser, view) = remote_browser(endpoint, policy, true);
        pump(&mut browser, 30).await;
        let Command::Observe(mut request) = observe(2) else {
            unreachable!()
        };
        request.existing = Some(view.clone());
        request.directory = BrowserDirectoryRef::ExistingObservation;
        request.freshness = BrowserFreshnessDemand::ExplicitRetry;
        observed(browser.command(&owner(1), Command::Observe(request.clone())));
        request.request_sequence = 3;
        request.interest = BrowserInterest::VisibleDirectory;
        request.freshness = BrowserFreshnessDemand::CachedAllowed;
        observed(browser.command(&owner(1), Command::Observe(request)));
        driver.blocked.store(false, Ordering::SeqCst);
        driver.gate.notify_one();
        pump(&mut browser, 200).await;
        let requests = driver.requests.lock().unwrap();
        assert_eq!(
            requests.len(),
            2,
            "{endpoint:?}: deferred ExplicitRetry must bypass requalification"
        );
        assert_eq!(
            requests[1].scheduling_class,
            BrowserInterest::ForegroundDirect
        );
        assert_eq!(
            requests[0].native_retry_origin,
            PreparationRetryOrigin::None
        );
        assert_eq!(
            requests[1].native_retry_origin,
            PreparationRetryOrigin::NativeExplicitRetry
        );
    }
}

#[tokio::test]
async fn review_completed_local_dirty_rescans_survive_two_equal_prefix_interruptions() {
    for axis in [
        BrowserLimitReason::Deadline,
        BrowserLimitReason::ResourceCapacity,
        BrowserLimitReason::ContinuationLost,
        BrowserLimitReason::Backpressure,
    ] {
        let driver = fake(false);
        driver.relative_deadline.store(true, Ordering::SeqCst);
        let mut policy = fixture_policy();
        if let PolicyValue::Decided(c) = &mut policy.calibration {
            c.restart_attempts = 1;
        }
        let mut browser =
            StorageBrowser::new(Arc::new(driver.clone()), driver.clock.clone(), policy).unwrap();
        browser.register_owner(owner(1)).unwrap();
        let mut root = registration(1, true);
        root.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
        browser.register_root(root).unwrap();
        let view = observed(browser.command(&owner(1), observe(1)));
        pump(&mut browser, 100).await;
        *driver.forced_limit.lock().unwrap() = Some(axis);
        let directory = browser.view(&owner(1), &view).unwrap().0.directory.clone();
        browser.invalidate(SourceInvalidation {
            directory,
            scope: NativeScope::Directory,
            extent: HintInvalidationExtent::Directory,
            reason: InvalidationReason::Changed,
            checkpoint: SourceCheckpoint::None,
        });
        for _ in 0..2 {
            pump(&mut browser, 100).await;
            assert!(
                !matches!(
                    browser.view(&owner(1), &view).unwrap().1.coverage.progress,
                    BrowserProgress::ProgressLimited { .. }
                ),
                "{axis:?}: dirty rescans must not freeze at the same prefix"
            );
            driver
                .clock
                .set(browser.next_deadline().expect("bounded retry").0);
        }
        *driver.forced_limit.lock().unwrap() = None;
        pump(&mut browser, 100).await;
        assert!(matches!(
            browser.view(&owner(1), &view).unwrap().1.coverage.traversal,
            BrowserTraversal::CompletedTraversal { .. }
        ));
    }
}

fn remote_browser(
    endpoint: EndpointKind,
    policy: BrowserPolicy,
    blocked: bool,
) -> (Arc<Fake>, StorageBrowser<Arc<Fake>>, BrowserViewRef) {
    let driver = fake(blocked);
    driver.relative_deadline.store(true, Ordering::SeqCst);
    let binding = remote_binding();
    let mut declared = traits();
    declared.endpoint = endpoint;
    declared.binding = Some(binding.clone());
    *driver.binding.lock().unwrap() = Some(binding.clone());
    *driver.reported_traits.lock().unwrap() = Some(declared);
    let mut browser =
        StorageBrowser::new(Arc::new(driver.clone()), driver.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    let mut root = registration(1, true);
    root.binding = Some(binding);
    root.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
    browser.register_root(root).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    (driver, browser, view)
}

#[tokio::test]
async fn review_remote_request_limits_keep_source_cadence_and_b07() {
    for endpoint in [
        EndpointKind::Sftp,
        EndpointKind::Ftps,
        EndpointKind::S3Compatible,
    ] {
        for limit in 0..6 {
            let mut policy = fixture_policy();
            if let PolicyValue::Decided(c) = &mut policy.calibration {
                c.restart_attempts = 1;
            }
            if let PolicyValue::Decided(s) = &mut policy.slice {
                match limit {
                    0 => s.logical_requests = 2,
                    1 => s.physical_attempts = 2,
                    3 => s.source_bytes = 5,
                    4 => s.batches = 2,
                    _ => {}
                }
            }
            if limit == 5
                && let PolicyValue::Decided(s) = &mut policy.scheduler
            {
                s.foreground_direct.requests_per_interval = 2;
                s.visible_directory.requests_per_interval = 2;
            }
            let (driver, mut browser, view) = remote_browser(endpoint, policy, false);
            if limit == 2 {
                *driver.forced_limit.lock().unwrap() = Some(BrowserLimitReason::Requests);
            }
            pump(&mut browser, 100).await;
            let progress = browser
                .view(&owner(1), &view)
                .unwrap()
                .1
                .coverage
                .progress
                .clone();
            if !matches!(progress, BrowserProgress::ProgressLimited { .. }) {
                let floor = if endpoint == EndpointKind::S3Compatible {
                    30_000
                } else {
                    60_000
                };
                let due = browser.next_deadline().expect("bounded remote retry");
                assert!(
                    due.0 >= driver.clock.now().0 + floor,
                    "{endpoint:?}, limit {limit}: do not replace source cadence with 1 s"
                );
                driver.clock.set(due.0);
                pump(&mut browser, 150).await;
            }
            assert!(
                matches!(
                    browser.view(&owner(1), &view).unwrap().1.coverage.progress,
                    BrowserProgress::ProgressLimited { .. }
                ),
                "{endpoint:?}, limit {limit}: finite B07 prefix"
            );
            assert!(driver.prepares.load(Ordering::SeqCst) <= 2);
        }
    }
}

#[tokio::test]
async fn review_sftp_and_ftps_requests_keep_exponential_recovery() {
    for endpoint in [EndpointKind::Sftp, EndpointKind::Ftps] {
        let mut policy = fixture_policy();
        if let PolicyValue::Decided(c) = &mut policy.calibration {
            c.restart_attempts = 10;
        }
        let (driver, mut browser, _) = remote_browser(endpoint, policy, false);
        *driver.forced_limit.lock().unwrap() = Some(BrowserLimitReason::Requests);
        for delay in [60_000, 120_000, 240_000] {
            pump(&mut browser, 100).await;
            let due = browser.next_deadline().expect("source recovery deadline");
            assert_eq!(due.0, driver.clock.now().0 + delay);
            driver.clock.set(due.0);
        }
    }
}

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
        reject_grant: crate::workspace_browser::contract::release_idle_prepared,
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
            super::super::policy::IDLE_PUMP_INTERVAL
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
                        state.finished_slice(
                            WorkCost::default(),
                            true,
                            RestartAccounting::LocalSharedRate,
                        );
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
    state.finished_slice(WorkCost::default(), true, RestartAccounting::Bounded);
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
    state.finished_slice(WorkCost::default(), true, RestartAccounting::Bounded);
    assert!(state.can_restart(Tick(3), false));
    state.begin(pass(&directory, 4, 0), &projection).unwrap();
    state.batch(
        &evidence(&directory, 3, 4),
        &NativeScope::Directory,
        3,
        OmissionCounts::default(),
    );
    state.partial(BrowserLimitReason::Deadline, true, Tick(4));
    state.finished_slice(WorkCost::default(), true, RestartAccounting::Bounded);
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
        state.finished_slice(WorkCost::default(), true, RestartAccounting::Bounded);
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
async fn terminal_before_join_waits_for_exit_wake_without_spinning() {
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
        assert!(
            tokio::time::timeout(Duration::from_millis(20), wake.notified())
                .await
                .is_err(),
            "a pending join must park, not continuously self-notify"
        );
        release.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(1), wake.notified())
            .await
            .expect("actual task exit wakes retirement");
        pump(&mut browser, 100).await;
        assert_eq!(browser.stats().running, 0);
    }
}

#[tokio::test]
async fn review_runner_panic_retires_without_a_ready_deadline_loop() {
    let driver = fake(false);
    driver.panic_in_next.store(true, Ordering::SeqCst);
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 100).await;
    driver.clock.set(20_000);
    pump(&mut browser, 20).await;
    assert_eq!(
        browser.stats().running,
        0,
        "a joined task with no terminal must retire"
    );
    assert_ne!(browser.next_deadline(), Some(driver.clock.now()));
    assert!(matches!(
        browser.view(&owner(1), &view).unwrap().1.coverage.traversal,
        BrowserTraversal::Partial {
            restart_required: true,
            ..
        }
    ));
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
        s.background_recognition.requests_per_interval = 2;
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
    // Both paid tokens must produce work; the next attempt waits at rate_end.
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

#[tokio::test]
async fn native_retry_origin_stays_none_when_explicit_work_becomes_a_probe() {
    let driver = fake(false);
    driver.resumable.store(true, Ordering::SeqCst);
    driver.same_name.store(true, Ordering::SeqCst);
    driver.probes.store(true, Ordering::SeqCst);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(slice) = &mut policy.slice {
        slice.batches = 2;
    }
    let mut browser =
        StorageBrowser::new(Arc::new(driver.clone()), driver.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 25).await;
    assert!(browser.view(&owner(1), &view).unwrap().1.has_probes());
    let Command::Observe(mut request) = observe(2) else {
        unreachable!()
    };
    request.existing = Some(view.clone());
    request.directory = BrowserDirectoryRef::ExistingObservation;
    request.freshness = BrowserFreshnessDemand::ExplicitRetry;
    observed(browser.command(&owner(1), Command::Observe(request)));
    pump(&mut browser, 40).await;
    let requests = driver.requests.lock().unwrap();
    let probe = requests
        .iter()
        .find(|request| request.purpose == OperationPurpose::Probe)
        .expect("actual probe prepare path");
    assert_eq!(probe.scheduling_class, BrowserInterest::ForegroundDirect);
    assert_eq!(probe.native_retry_origin, PreparationRetryOrigin::None);
    assert!(
        requests
            .iter()
            .all(|request| request.native_retry_origin == PreparationRetryOrigin::None)
    );
}

#[tokio::test]
async fn native_retry_prepay_failure_keeps_limited_scope_and_emits_no_origin() {
    let driver = fake(false);
    driver.relative_deadline.store(true, Ordering::SeqCst);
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
    let original = browser.view(&owner(1), &view).unwrap().1.coverage.clone();
    browser.test_fail_next_lease_funding();
    let Command::Observe(mut request) = observe(2) else {
        unreachable!()
    };
    request.existing = Some(view.clone());
    request.directory = BrowserDirectoryRef::ExistingObservation;
    request.freshness = BrowserFreshnessDemand::ExplicitRetry;
    observed(browser.command(&owner(1), Command::Observe(request)));
    assert_eq!(browser.view(&owner(1), &view).unwrap().1.coverage, original);
    driver.clock.set(100);
    pump(&mut browser, 100).await;
    let requests = driver.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].native_retry_origin,
        PreparationRetryOrigin::None
    );
}
