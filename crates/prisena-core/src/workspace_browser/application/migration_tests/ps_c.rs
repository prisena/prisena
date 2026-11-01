//! PS-C/C3: batch delivery, rate, freshness and cancellation at the native seam.
use super::*;
use prisena_format_plugin_host::root_handle::HeldCandidate;
use std::sync::Condvar;

struct Names(Arc<AtomicUsize>);
impl BoundWorkspaceFormatRecognizer for Names {
    fn recognize(&self, _: &std::path::Path) -> WorkspaceFormatRecognition {
        WorkspaceFormatRecognition::NotTarget
    }
    fn recognize_held(&self, candidate: &HeldCandidate) -> WorkspaceFormatRecognition {
        self.0.fetch_add(1, Ordering::AcqRel);
        candidate.open().unwrap();
        WorkspaceFormatRecognition::NotTarget
    }
}

async fn names(
    browser: &Arc<ApplicationBrowser>,
    count: usize,
) -> (
    tempfile::TempDir,
    BrowserDocument,
    FirstWindow,
    Arc<AtomicUsize>,
) {
    let directory = fixture();
    for n in 0..count {
        std::fs::write(directory.path().join(format!("file-{n:03}")), b"source").unwrap();
    }
    let document = local(browser, directory.path()).await;
    let window = first_window_rows(browser, &document, count, count)
        .await
        .unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    browser.state.lock().unwrap().recognizer = Some(recognition::Recognizer::Local(Arc::new(
        Names(calls.clone()),
    )));
    (directory, document, window, calls)
}

fn ack(
    browser: &ApplicationBrowser,
    document: &BrowserDocument,
    view: &BrowserViewRef,
    sequence: u64,
) {
    let request_sequence = browser.state.lock().unwrap().receipts.high_water + 1;
    assert!(!matches!(
        outcome(browser.command(document, BrowserCommandKind::Ack,
            &serde_json::json!({"requestSequence": request_sequence, "view": view, "sequence": sequence}),
            None, Ok(()))),
        BrowserReceiptOutcome::Refused { .. }
    ));
}

fn recognized(
    browser: &ApplicationBrowser,
    document: &BrowserDocument,
    view: &BrowserViewRef,
) -> usize {
    let state = browser.state.lock().unwrap();
    let engine = state.engine.as_ref().unwrap();
    with_engine!(engine, core, {
        core.view(&document.0, view)
            .unwrap()
            .0
            .rows
            .iter()
            .filter(|row| {
                !matches!(
                    row.wire.recognition,
                    BrowserRecognition::Unknown | BrowserRecognition::Checking
                )
            })
            .count()
    })
}

#[tokio::test]
async fn ps_c_batch_publishes_one_patch_with_unchanged_magic_results() {
    let directory = fixture();
    for (name, content) in [
        ("valid.parquet", b"PAR1PAR1".as_slice()),
        ("invalid.parquet", b"ordinary".as_slice()),
        ("valid.txt", b"PAR1PAR1".as_slice()),
        ("second.parquet", b"PAR1PAR1".as_slice()),
    ] {
        std::fs::write(directory.path().join(name), content).unwrap();
    }
    let browser = service();
    let document = local(&browser, directory.path()).await;
    let window = first_window_rows(&browser, &document, 4, 4).await.unwrap();
    ack(&browser, &document, &window.view, window.sequence);
    let bound = {
        let mut state = browser.state.lock().unwrap();
        let bound = wpp::MagicFormats
            .bind_shared_root(state.local_handle.clone().unwrap())
            .unwrap();
        state.recognizer = Some(recognition::Recognizer::Local(bound.clone()));
        bound
    };
    browser.recognize_next().await;
    assert_eq!(recognized(&browser, &document, &window.view), 4);
    let mut patches = Vec::new();
    {
        let mut state = browser.state.lock().unwrap();
        let engine = state.engine.as_mut().unwrap();
        while let Some(event) =
            with_engine!(engine, core, core.next_event(&document.0, &window.view)).unwrap()
        {
            if let BrowserEventBody::Patch { patch } = event.body {
                patches.push((event.sequence, patch));
            }
        }
    }
    assert_eq!(patches.len(), 1, "one batch needs one content ACK");
    let (sequence, patch) = &patches[0];
    assert_eq!(patch.upserts.len(), 4);
    for entry in &patch.upserts {
        let expected = bound.recognize(std::path::Path::new(&entry.name.display));
        match expected {
            WorkspaceFormatRecognition::NotTarget => {
                assert_eq!(entry.recognition, BrowserRecognition::NotTarget)
            }
            WorkspaceFormatRecognition::Candidate { format_id } => assert_eq!(
                entry.recognition,
                BrowserRecognition::Candidates {
                    candidates: vec![BrowserFormatCandidate {
                        format_id,
                        callability: BrowserQualificationState::Unknown,
                    }]
                }
            ),
            other => panic!("unexpected reference result: {other:?}"),
        }
    }
    ack(&browser, &document, &window.view, *sequence);
    browser.close();
}

#[tokio::test]
async fn ps_c_batch_charges_every_candidate_and_resumes_after_rate_interval() {
    let clock = Arc::new(ReviewClock::default());
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let browser = ApplicationBrowser::with_runtime(Arc::new(Runtime {
        scheduler: Scheduler::new(policy, clock.now()),
        clock: clock.clone(),
    }))
    .unwrap();
    let (_directory, document, window, calls) = names(&browser, 4).await;
    let account = {
        let state = browser.state.lock().unwrap();
        let engine = state.engine.as_ref().unwrap();
        with_engine!(
            engine,
            core,
            Account::observation(
                &core.view(&document.0, &window.view).unwrap().0.directory,
                None
            )
        )
    };
    for _ in 0..policy
        .scheduler
        .background_recognition
        .requests_per_interval
        - 2
    {
        browser
            .runtime
            .scheduler
            .admit_rate(
                &account,
                BrowserInterest::BackgroundRecognition,
                false,
                clock.now(),
            )
            .unwrap();
    }
    assert!(browser.recognize_next().await);
    assert_eq!(calls.load(Ordering::Acquire), 2);
    assert_eq!(recognized(&browser, &document, &window.view), 2);
    assert_eq!(
        browser.candidate_deadline(),
        Some(Tick(policy.scheduler.rate_interval.as_millis() as u64))
    );
    assert!(!browser.recognize_next().await);
    assert_eq!(calls.load(Ordering::Acquire), 2);
    clock.0.store(
        policy.scheduler.rate_interval.as_millis() as u64 - 1,
        Ordering::Release,
    );
    assert!(!browser.recognize_next().await);
    assert_eq!(calls.load(Ordering::Acquire), 2);
    clock.0.store(
        policy.scheduler.rate_interval.as_millis() as u64,
        Ordering::Release,
    );
    assert!(browser.recognize_next().await);
    assert_eq!(calls.load(Ordering::Acquire), 4);
    assert_eq!(recognized(&browser, &document, &window.view), 4);
    assert!(!browser.recognize_next().await);
    browser.close();
}

#[tokio::test]
async fn ps_c_batch_row_limit_leaves_remaining_candidates_for_another_turn() {
    let browser = service();
    let (_directory, document, window, calls) = names(&browser, 50).await;
    browser.recognize_next().await;
    let first = calls.load(Ordering::Acquire);
    assert!((1..=32).contains(&first));
    assert!(first < window.rows);
    for _ in 0..50 {
        if recognized(&browser, &document, &window.view) == 50 {
            break;
        }
        browser.recognize_next().await;
    }
    assert_eq!(calls.load(Ordering::Acquire), 50);
    assert_eq!(recognized(&browser, &document, &window.view), 50);
    browser.close();
}

struct Blocked {
    calls: Arc<AtomicUsize>,
    entered: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    release: Arc<(Mutex<bool>, Condvar)>,
}
impl BoundWorkspaceFormatRecognizer for Blocked {
    fn recognize(&self, _: &std::path::Path) -> WorkspaceFormatRecognition {
        WorkspaceFormatRecognition::NotTarget
    }
    fn recognize_held(&self, candidate: &HeldCandidate) -> WorkspaceFormatRecognition {
        self.calls.fetch_add(1, Ordering::AcqRel);
        candidate.open().unwrap();
        if let Some(entered) = self.entered.lock().unwrap().take() {
            let _ = entered.send(());
            let (ready, wake) = &*self.release;
            let _guard = wake
                .wait_while(ready.lock().unwrap(), |ready| !*ready)
                .unwrap();
        }
        WorkspaceFormatRecognition::NotTarget
    }
}

struct Release(Arc<(Mutex<bool>, Condvar)>);
impl Drop for Release {
    fn drop(&mut self) {
        let (ready, wake) = &*self.0;
        *ready.lock().unwrap() = true;
        wake.notify_all();
    }
}

fn block(
    browser: &Arc<ApplicationBrowser>,
    calls: Arc<AtomicUsize>,
) -> (Release, tokio::sync::oneshot::Receiver<()>) {
    let (entered, receiver) = tokio::sync::oneshot::channel();
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    browser.state.lock().unwrap().recognizer =
        Some(recognition::Recognizer::Local(Arc::new(Blocked {
            calls,
            entered: Mutex::new(Some(entered)),
            release: release.clone(),
        })));
    (Release(release), receiver)
}

async fn drained(browser: &ApplicationBrowser) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            browser.runtime.scheduler.collect_retired();
            let usage = browser.runtime.scheduler.usage();
            if usage.tasks == 0 && usage.file_descriptors == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn ps_c_batch_wall_stops_admitting_after_one_slow_candidate() {
    let browser = service();
    let (_directory, document, window, calls) = names(&browser, 4).await;
    let (release, entered) = block(&browser, calls.clone());
    let worker = browser.clone();
    let task = tokio::spawn(async move { worker.recognize_next().await });
    tokio::time::timeout(Duration::from_secs(5), entered)
        .await
        .unwrap()
        .unwrap();
    // Exceed the adopted admission wall without racing an arbitrary I/O delay.
    tokio::time::sleep(Duration::from_millis(25)).await;
    drop(release);
    task.await.unwrap();
    assert_eq!(calls.load(Ordering::Acquire), 1);
    assert_eq!(recognized(&browser, &document, &window.view), 1);
    browser.close();
    drained(&browser).await;
}

#[tokio::test]
async fn ps_c_batch_cancellation_keeps_payment_until_blocking_work_exits() {
    for cancellation in ["abort", "document", "view", "close"] {
        let browser = service();
        let (_directory, document, window, calls) = names(&browser, 4).await;
        let (release, entered) = block(&browser, calls.clone());
        let worker = browser.clone();
        let task = tokio::spawn(async move { worker.recognize_next().await });
        tokio::time::timeout(Duration::from_secs(5), entered)
            .await
            .unwrap()
            .unwrap();
        match cancellation {
            "abort" => task.abort(),
            "document" => browser.replace_document(),
            "view" => {
                let sequence = browser.state.lock().unwrap().receipts.high_water + 1;
                browser.command(
                    &document,
                    BrowserCommandKind::Release,
                    &serde_json::json!({"requestSequence":sequence,"view":window.view}),
                    None,
                    Ok(()),
                );
            }
            "close" => browser.close(),
            _ => unreachable!(),
        }
        if cancellation == "abort" {
            // Await the abort so the future's stop guard has certainly fired.
            assert!(task.await.unwrap_err().is_cancelled());
            assert!(browser.runtime.scheduler.usage().tasks > 0);
            assert!(browser.runtime.scheduler.usage().file_descriptors > 1);
            drop(release);
            tokio::time::timeout(Duration::from_secs(5), async {
                // The blocking task has no joined handle after abort. Wait for
                // its operation payment rather than assuming abort joined it.
                while browser.runtime.scheduler.usage().permits > 0 {
                    browser.pump();
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            })
            .await
            .unwrap();
            assert_eq!(recognized(&browser, &document, &window.view), 0);
        } else {
            assert!(browser.runtime.scheduler.usage().tasks > 0);
            assert!(browser.runtime.scheduler.usage().file_descriptors > 0);
            drop(release);
            task.await.unwrap();
        }
        assert_eq!(calls.load(Ordering::Acquire), 1, "{cancellation}");
        browser.close();
        drained(&browser).await;
    }
}

#[tokio::test]
async fn ps_c_parent_replacement_during_batch_refuses_completed_results() {
    let directory = fixture();
    let selected = directory.path().join("selected");
    std::fs::create_dir(&selected).unwrap();
    for name in ["a", "b"] {
        std::fs::write(selected.join(name), b"source").unwrap();
    }
    let browser = service();
    let document = local(&browser, &selected).await;
    let window = first_window_rows(&browser, &document, 2, 2).await.unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let (release, entered) = block(&browser, calls);
    let worker = browser.clone();
    let task = tokio::spawn(async move { worker.recognize_next().await });
    tokio::time::timeout(Duration::from_secs(5), entered)
        .await
        .unwrap()
        .unwrap();
    std::fs::rename(&selected, directory.path().join("old")).unwrap();
    std::fs::create_dir(&selected).unwrap();
    drop(release);
    task.await.unwrap();
    {
        let state = browser.state.lock().unwrap();
        let engine = state.engine.as_ref().unwrap();
        with_engine!(engine, core, {
            let rows = &core.view(&document.0, &window.view).unwrap().0.rows;
            assert!(
                rows.iter().any(|row| matches!(
                    row.wire.recognition,
                    BrowserRecognition::Unavailable { .. }
                ))
            );
            assert!(
                rows.iter()
                    .all(|row| row.wire.recognition != BrowserRecognition::NotTarget)
            );
        });
    }
    browser.close();
    drained(&browser).await;
}

#[tokio::test]
async fn ps_c_deep_parent_uses_existing_walk_when_cache_fd_quote_cannot_fit() {
    let browser = service();
    let directory = fixture();
    let mut selected = directory.path().to_owned();
    let cap = browser
        .runtime
        .scheduler
        .policy()
        .scheduler
        .per_root
        .file_descriptors;
    for _ in 0..cap {
        selected.push("child");
    }
    std::fs::create_dir_all(&selected).unwrap();
    for name in ["a", "b"] {
        std::fs::write(selected.join(name), b"source").unwrap();
    }
    let document = local(&browser, &selected).await;
    let window = first_window_rows(&browser, &document, 2, 2).await.unwrap();
    {
        let state = browser.state.lock().unwrap();
        let engine = state.engine.as_ref().unwrap();
        let entry = with_engine!(engine, core, {
            let display = &core.view(&document.0, &window.view).unwrap().0.rows[0]
                .wire
                .display_id;
            core.entry_witness(&document.0, &window.view, display)
                .unwrap()
        });
        let root = state.local_handle.as_ref().unwrap();
        let (file_descriptors, bytes) = root
            .recognition_parent_resources(entry.local_directory.as_ref().unwrap())
            .unwrap();
        assert!(file_descriptors > cap);
        assert!(
            browser
                .runtime
                .scheduler
                .reserve(
                    Account::observation(&entry.directory, entry.binding.as_ref()),
                    LiveResources {
                        file_descriptors,
                        bytes,
                        ..Default::default()
                    },
                )
                .is_err()
        );
    }
    let calls = Arc::new(AtomicUsize::new(0));
    browser.state.lock().unwrap().recognizer = Some(recognition::Recognizer::Local(Arc::new(
        Names(calls.clone()),
    )));
    browser.recognize_next().await;
    browser.recognize_next().await;
    assert_eq!(calls.load(Ordering::Acquire), 2);
    assert_eq!(recognized(&browser, &document, &window.view), 2);
    browser.close();
    drained(&browser).await;
}

#[tokio::test]
async fn ps_c_entry_replacement_inside_recognizer_refuses_the_result() {
    struct ReplaceEntry;
    impl BoundWorkspaceFormatRecognizer for ReplaceEntry {
        fn recognize(&self, _: &std::path::Path) -> WorkspaceFormatRecognition {
            unreachable!("held authority required");
        }
        fn recognize_held(&self, candidate: &HeldCandidate) -> WorkspaceFormatRecognition {
            candidate.open().unwrap();
            let path = candidate.display_path();
            std::fs::rename(&path, path.with_extension("old")).unwrap();
            std::fs::write(&path, b"source").unwrap();
            WorkspaceFormatRecognition::Candidate {
                format_id: "parquet".into(),
            }
        }
    }
    let browser = service();
    let (_directory, document, window, _) = names(&browser, 1).await;
    browser.state.lock().unwrap().recognizer =
        Some(recognition::Recognizer::Local(Arc::new(ReplaceEntry)));
    browser.recognize_next().await;
    {
        let state = browser.state.lock().unwrap();
        let engine = state.engine.as_ref().unwrap();
        assert!(with_engine!(
            engine,
            core,
            matches!(
                core.view(&document.0, &window.view).unwrap().0.rows[0]
                    .wire
                    .recognition,
                BrowserRecognition::Unavailable { .. }
            )
        ));
    }
    browser.close();
    drained(&browser).await;
}
