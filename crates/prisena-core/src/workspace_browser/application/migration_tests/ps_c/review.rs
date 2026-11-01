use super::*;

fn hold_watch(
    browser: &ApplicationBrowser,
) -> (
    Arc<super::super::super::super::driver::local::LocalSync>,
    tokio::sync::oneshot::Sender<()>,
) {
    let state = browser.state.lock().unwrap();
    let Some(Engine::Local(core)) = state.engine.as_ref() else {
        panic!("local fixture");
    };
    let sync = core.driver().driver.sync().unwrap().clone();
    let gate = sync.test_hold_startup();
    (sync, gate)
}

async fn idle(browser: &ApplicationBrowser) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            browser.pump();
            let running = {
                let state = browser.state.lock().unwrap();
                let engine = state.engine.as_ref().unwrap();
                with_engine!(engine, core, core.stats().running)
            };
            if running == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn ps_c_batch_keeps_watched_root_pass_and_open_fd_headroom() {
    for depth in [0, 3] {
        for open_before_batch in [false, true] {
            let browser = service();
            let directory = fixture();
            let relative = if depth == 0 {
                std::path::Path::new("")
            } else {
                std::path::Path::new("a/b/c")
            };
            let selected = directory.path().join(relative);
            std::fs::create_dir_all(&selected).unwrap();
            for n in 0..4 {
                std::fs::write(selected.join(format!("file-{n}")), b"source").unwrap();
            }
            let document = local(&browser, directory.path()).await;
            if depth > 0 {
                // Keep one observation while starting below the authorized Root:
                // the recognizer really receives a D=3 DirectoryWitness.
                let mut state = browser.state.lock().unwrap();
                let mut root = registration(
                    &document,
                    BrowserRootId("root-test".into()),
                    state.mount,
                    None,
                );
                root.locator = b"a/b/c".to_vec();
                root.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
                let engine = state.engine.as_mut().unwrap();
                with_engine!(
                    engine,
                    core,
                    core.remove_root(document.0.window, &root.root)
                );
                with_engine!(engine, core, core.register_root(root)).unwrap();
            }
            let (sync, watch_gate) = hold_watch(&browser);
            let window = first_window_rows(&browser, &document, 4, 4).await.unwrap();
            idle(&browser).await;
            assert!(
                sync.test_control().is_some(),
                "watch owns its actual startup reservation"
            );
            assert_eq!(browser.runtime.scheduler.usage().file_descriptors, 1 + 8);
            let payment = BatchPayment::new(&browser, &document, &window.view);
            let selection = first_selection(&browser, &document);
            let mut pass = None;
            let mut open = None;
            if open_before_batch {
                pass = Some(
                    browser
                        .runtime
                        .scheduler
                        .reserve(
                            payment.account.clone(),
                            browser.runtime.scheduler.policy().scheduler.per_pass,
                        )
                        .unwrap(),
                );
                open = Some(browser.prepare_open(&document, &selection).unwrap());
            }
            let calls = Arc::new(AtomicUsize::new(0));
            let (release, entered) = block(&browser, calls);
            let worker = browser.clone();
            let task = tokio::spawn(async move { worker.recognize_next().await });
            tokio::time::timeout(Duration::from_secs(5), entered)
                .await
                .unwrap()
                .unwrap();
            payment.assert_held();
            if pass.is_none() {
                pass = Some(
                    browser
                        .runtime
                        .scheduler
                        .reserve(
                            payment.account.clone(),
                            browser.runtime.scheduler.policy().scheduler.per_pass,
                        )
                        .expect("recognition must leave the original full Pass quote available"),
                );
            }
            drop(open.take());
            open = Some(
                browser
                    .prepare_open(&document, &selection)
                    .expect("recognition must leave a full foreground Open quote available"),
            );
            assert_eq!(
                browser.runtime.scheduler.usage().file_descriptors,
                1 + 8 + 6 + 8 + 8
            );
            drop(release);
            assert!(task.await.unwrap());
            payment.released().await;
            drop(open);
            drop(pass);
            browser.close();
            drop(watch_gate);
        }
    }
}

#[tokio::test]
async fn ps_c_watched_directory_candidate_completes_with_open_and_pass() {
    struct DirectoryRule(Arc<AtomicUsize>);
    impl BoundWorkspaceFormatRecognizer for DirectoryRule {
        fn max_marker_fds(&self) -> u32 {
            1
        }
        fn recognize(&self, _: &std::path::Path) -> WorkspaceFormatRecognition {
            unreachable!()
        }
        fn recognize_held(&self, candidate: &HeldCandidate) -> WorkspaceFormatRecognition {
            let directory = candidate.open().unwrap();
            let metadata = rustix::fs::statat(
                &directory,
                "_delta_log",
                rustix::fs::AtFlags::SYMLINK_NOFOLLOW,
            )
            .unwrap();
            assert_eq!(
                rustix::fs::FileType::from_raw_mode(metadata.st_mode),
                rustix::fs::FileType::Directory
            );
            self.0.fetch_add(1, Ordering::AcqRel);
            WorkspaceFormatRecognition::Candidate {
                format_id: "delta".into(),
            }
        }
    }
    let browser = service();
    let directory = fixture();
    std::fs::create_dir_all(directory.path().join("table/_delta_log")).unwrap();
    let document = local(&browser, directory.path()).await;
    let (sync, watch_gate) = hold_watch(&browser);
    let window = first_window_rows(&browser, &document, 1, 1).await.unwrap();
    idle(&browser).await;
    assert!(sync.test_control().is_some());
    assert_eq!(browser.runtime.scheduler.usage().file_descriptors, 9);
    let calls = Arc::new(AtomicUsize::new(0));
    browser.state.lock().unwrap().recognizer = Some(recognition::Recognizer::Local(Arc::new(
        DirectoryRule(calls.clone()),
    )));
    let selection = first_selection(&browser, &document);
    let payment = BatchPayment::new(&browser, &document, &window.view);
    let pass = browser
        .runtime
        .scheduler
        .reserve(
            payment.account.clone(),
            browser.runtime.scheduler.policy().scheduler.per_pass,
        )
        .unwrap();
    let open = browser.prepare_open(&document, &selection).unwrap();
    let weak = Arc::downgrade(&browser);
    let account = payment.account.clone();
    browser.recognition_hooks.lock().unwrap().after_candidate = Some(Box::new(move || {
        let browser = weak.upgrade().unwrap();
        assert_eq!(
            browser
                .runtime
                .scheduler
                .class_usage(&account, BrowserInterest::BackgroundRecognition)
                .file_descriptors,
            7
        );
        assert_eq!(browser.runtime.scheduler.usage().file_descriptors, 32);
        assert!(
            browser
                .runtime
                .scheduler
                .recognition_witness_usage(&account)
                .bytes
                > 0
        );
    }));
    let progressed = browser.recognize_next().await;
    let read = calls.load(Ordering::Acquire);
    let settled = recognized(&browser, &document, &window.view);
    payment.released().await;
    drop(open);
    assert!(browser.prepare_open(&document, &selection).is_ok());
    drop(pass);
    browser.close();
    drop(watch_gate);
    assert!(
        progressed && read == 1 && settled == 1,
        "compiled directory rule uses 7 FD while watch, Open and Pass remain funded"
    );
}

#[tokio::test]
async fn ps_c_transient_parent_failure_retries_each_candidate() {
    for failures in [1, 2, 3] {
        let browser = service();
        let (_directory, document, window, calls) = names(&browser, 4).await;
        let payment = BatchPayment::new(&browser, &document, &window.view);
        browser.recognition_hooks.lock().unwrap().parent_failures = failures;
        assert!(browser.recognize_next().await);
        assert_eq!(
            calls.load(Ordering::Acquire),
            if failures < 3 { 4 } else { 3 }
        );
        let results = outcomes(&browser, &document, &window.view);
        assert_eq!(
            results
                .iter()
                .filter(|value| matches!(value, BrowserRecognition::Unavailable { .. }))
                .count(),
            usize::from(failures == 3)
        );
        payment.released().await;
        browser.close();
    }
}

fn outcomes(
    browser: &ApplicationBrowser,
    document: &BrowserDocument,
    view: &BrowserViewRef,
) -> Vec<BrowserRecognition> {
    let state = browser.state.lock().unwrap();
    let engine = state.engine.as_ref().unwrap();
    with_engine!(
        engine,
        core,
        core.view(&document.0, view)
            .unwrap()
            .0
            .rows
            .iter()
            .map(|row| row.wire.recognition.clone())
            .collect()
    )
}

#[tokio::test]
async fn ps_c_stale_before_blocking_start_still_runs_its_paid_first_candidate() {
    let browser = service();
    let (_directory, document, window, calls) = names(&browser, 4).await;
    let payment = BatchPayment::new(&browser, &document, &window.view);
    let weak = Arc::downgrade(&browser);
    browser.recognition_hooks.lock().unwrap().before_batch = Some(Box::new(move || {
        weak.upgrade().unwrap().replace_document();
    }));
    assert!(
        browser.recognize_next().await,
        "a paid candidate produces work even after document retirement"
    );
    assert_eq!(calls.load(Ordering::Acquire), 1);
    payment.released().await;
    browser.close();
}

#[tokio::test]
async fn ps_c_final_batch_fence_marks_an_aba_interval_unavailable() {
    let browser = service();
    let (directory, document, window, calls) = names(&browser, 4).await;
    let payment = BatchPayment::new(&browser, &document, &window.view);
    let selected = directory.path().canonicalize().unwrap();
    let old = selected.with_extension("aba");
    let (before_path, before_old) = (selected.clone(), old.clone());
    {
        let mut hooks = browser.recognition_hooks.lock().unwrap();
        hooks.before_final = Some(Box::new(move || {
            std::fs::rename(&before_path, &before_old).unwrap();
            std::fs::create_dir(before_path).unwrap();
        }));
        hooks.after_final = Some(Box::new(move || {
            std::fs::remove_dir(&selected).unwrap();
            std::fs::rename(old, selected).unwrap();
        }));
    }
    assert!(browser.recognize_next().await);
    assert_eq!(
        calls.load(Ordering::Acquire),
        4,
        "all per-candidate fences passed before the final hook"
    );
    assert!(
        outcomes(&browser, &document, &window.view)
            .iter()
            .all(|result| matches!(result, BrowserRecognition::Unavailable { .. }))
    );
    payment.released().await;
    browser.close();
}

#[tokio::test]
async fn ps_c_bad_locator_exclusion_reaches_one_application_patch() {
    let browser = service();
    let (_directory, document, window, calls) = names(&browser, 4).await;
    ack(&browser, &document, &window.view, window.sequence);
    let payment = BatchPayment::new(&browser, &document, &window.view);
    {
        let mut state = browser.state.lock().unwrap();
        let engine = state.engine.as_mut().unwrap();
        with_engine!(engine, core, {
            let rejected = core.view(&document.0, &window.view).unwrap().0.rows[1]
                .wire
                .display_id
                .clone();
            core.test_bad_recognition_locator(rejected);
        });
    }
    assert!(browser.recognize_next().await);
    assert_eq!(calls.load(Ordering::Acquire), 3);
    let mut patches = Vec::new();
    {
        let mut state = browser.state.lock().unwrap();
        let engine = state.engine.as_mut().unwrap();
        while let Some(event) =
            with_engine!(engine, core, core.next_event(&document.0, &window.view)).unwrap()
        {
            if let BrowserEventBody::Patch { patch } = event.body {
                patches.push(patch);
            }
        }
    }
    assert_eq!(patches.len(), 1);
    assert_eq!(patches[0].upserts.len(), 4);
    assert_eq!(
        patches[0]
            .upserts
            .iter()
            .filter(|row| matches!(row.recognition, BrowserRecognition::Unavailable { .. }))
            .count(),
        1
    );
    payment.released().await;
    browser.close();
}

#[tokio::test]
async fn ps_c_recognizer_panic_drops_its_original_payment_and_backs_off() {
    struct Panic(Arc<AtomicUsize>);
    impl BoundWorkspaceFormatRecognizer for Panic {
        fn recognize(&self, _: &std::path::Path) -> WorkspaceFormatRecognition {
            unreachable!()
        }
        fn recognize_held(&self, candidate: &HeldCandidate) -> WorkspaceFormatRecognition {
            candidate.open().unwrap();
            self.0.fetch_add(1, Ordering::AcqRel);
            panic!("injected recognizer failure");
        }
    }
    let browser = service();
    let (_directory, document, window, calls) = names(&browser, 4).await;
    let payment = BatchPayment::new(&browser, &document, &window.view);
    browser.state.lock().unwrap().recognizer = Some(recognition::Recognizer::Local(Arc::new(
        Panic(calls.clone()),
    )));
    assert!(!browser.recognize_next().await);
    assert_eq!(calls.load(Ordering::Acquire), 1);
    payment.released().await;
    assert!(
        outcomes(&browser, &document, &window.view)
            .iter()
            .all(|r| *r == BrowserRecognition::Unknown)
    );
    browser.close();
}
