use super::*;
use serde_json::json;

/// Review P1-1: the pump consumes an early wake while the command is still
/// waiting for its state lock. A separate thread holds that lock so the test
/// never holds a synchronous mutex across an await.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn command_wakes_the_pump_after_its_state_change() {
    let browser = service();
    let document = browser.document();
    let early = browser.wake.notified();
    tokio::pin!(early);
    early.as_mut().enable();
    let (locked, lock_ready) = tokio::sync::oneshot::channel();
    let (release, released) = std::sync::mpsc::channel();
    let holder = browser.clone();
    let holding = std::thread::spawn(move || {
        let guard = holder.state.lock().unwrap();
        locked.send(()).unwrap();
        released.recv().unwrap();
        drop(guard);
    });
    lock_ready.await.unwrap();
    let worker = browser.clone();
    let command = std::thread::spawn(move || {
        worker.command(
            &document,
            BrowserCommandKind::Release,
            &json!({"requestSequence":1,"view":{"lease":"lease-0","epoch":1}}),
            None,
            Ok(()),
        )
    });
    tokio::time::timeout(Duration::from_secs(1), early)
        .await
        .unwrap();
    let late = browser.wake.notified();
    tokio::pin!(late);
    late.as_mut().enable();
    release.send(()).unwrap();
    holding.join().unwrap();
    command.join().unwrap();
    tokio::time::timeout(Duration::from_millis(50), late)
        .await
        .expect("a command must wake the pump after applying and recording its state");
}

pub(super) fn service() -> Arc<ApplicationBrowser> {
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    ApplicationBrowser::with_runtime(Arc::new(Runtime {
        scheduler: Scheduler::new(policy, clock.now()),
        clock,
    }))
    .unwrap()
}

#[test]
fn ps_e_retirement_changes_wake_the_pump() {
    use super::super::sim::exec::poll_once;
    use std::pin::pin;

    for transition in ["remove", "replace", "close", "fence", "select"] {
        let browser = service();
        let document = browser.document();
        browser.select_root(&document, "root-test").unwrap();
        // Consume any earlier notification: only the retirement may wake us.
        let _ = poll_once(pin!(browser.wake.notified()));
        match transition {
            "remove" => browser.remove_root("root-test"),
            "replace" => browser.replace_document(),
            "close" => browser.close(),
            "fence" => browser.fence(),
            "select" => browser.select_root(&document, "replacement").unwrap(),
            _ => unreachable!(),
        }
        assert!(
            poll_once(pin!(browser.wake.notified())).is_ready(),
            "{transition} must notify after changing the native state"
        );
        let state = browser.state.lock().unwrap();
        match transition {
            "remove" | "close" => assert!(state.root.is_none()),
            "replace" => assert_ne!(state.owner, document.0),
            "fence" => assert!(!state.live),
            "select" => assert_eq!(state.root.as_ref().unwrap().0, "replacement"),
            _ => unreachable!(),
        }
    }
}

#[tokio::test]
async fn ps_e_closed_pump_keeps_reaping_its_retired_owners() {
    struct Retiring {
        live: Arc<std::sync::atomic::AtomicBool>,
        dropped: Option<tokio::sync::oneshot::Sender<()>>,
    }
    impl RetainedOwnership for Retiring {
        fn live_resources(&self) -> LiveResources {
            LiveResources {
                tasks: u32::from(self.live.load(std::sync::atomic::Ordering::Acquire)),
                ..LiveResources::default()
            }
        }
    }
    impl Drop for Retiring {
        fn drop(&mut self) {
            let _ = self.dropped.take().unwrap().send(());
        }
    }
    let browser = service();
    let document = browser.document();
    let scheduler = browser.runtime.scheduler.clone();
    let baseline = scheduler.owner_usage(&document.0);
    let payment = scheduler
        .reserve(
            control_account(&document.0),
            LiveResources {
                tasks: 1,
                ..LiveResources::default()
            },
        )
        .unwrap();
    let live = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let (dropped, retired) = tokio::sync::oneshot::channel();
    scheduler.retain_until_released(
        payment,
        Box::new(Retiring {
            live: live.clone(),
            dropped: Some(dropped),
        }),
        ResourceSettlement::Quarantined,
    );
    browser.start();
    browser.close();
    tokio::task::yield_now().await;
    assert_eq!(scheduler.owner_usage(&document.0).tasks, baseline.tasks + 1);
    live.store(false, std::sync::atomic::Ordering::Release);
    browser.wake.notify_one();
    // Watchdog only: release is an event, never a real-time product deadline.
    tokio::time::timeout(Duration::from_secs(5), retired)
        .await
        .expect("closing the UI must not stop its retained-owner reaper")
        .unwrap();
    assert_eq!(scheduler.owner_usage(&document.0), baseline);
}

#[tokio::test]
async fn ps_e_round2_closed_task_payment_parks_until_release_then_exits() {
    use super::super::sim::exec::poll_once;
    use std::pin::pin;

    for fence_only in [false, true] {
        let browser = service();
        let document = browser.document();
        let scheduler = browser.runtime.scheduler.clone();
        let baseline = scheduler.owner_usage(&document.0);
        let payment = scheduler
            .reserve(
                control_account(&document.0),
                LiveResources {
                    tasks: 1,
                    ..LiveResources::default()
                },
            )
            .unwrap();
        if fence_only {
            browser.fence();
        } else {
            browser.close();
        }
        let _ = poll_once(pin!(browser.wake.notified()));
        let mut progress = browser.pump_progress.subscribe();
        browser.start();
        tokio::time::timeout(Duration::from_secs(120), progress.wait_for(|p| p.turns > 0))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            progress.borrow_and_update().interval,
            None,
            "a task that never exits must not leave a periodic timer"
        );
        assert!(
            tokio::time::timeout(
                super::super::policy::IDLE_PUMP_INTERVAL * 2,
                progress.changed()
            )
            .await
            .is_err(),
            "a parked task must not create periodic cleanup turns"
        );
        assert_eq!(scheduler.owner_usage(&document.0).tasks, baseline.tasks + 1);
        drop(payment);
        tokio::time::timeout(Duration::from_secs(120), progress.wait_for(|p| p.exited))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(scheduler.owner_usage(&document.0), baseline);
    }
}

#[tokio::test]
async fn idle_pump_has_a_one_second_floor_and_no_recognition_worker() {
    let browser = service();
    assert!(browser.pump_interval() >= Duration::from_secs(1));
    assert_eq!(browser.recognition_deadline(), None);
    browser.start();
    tokio::task::yield_now().await;
    assert!(
        !browser
            .recognizing
            .load(std::sync::atomic::Ordering::Acquire)
    );
    browser.close();
}

pub(super) fn fixture() -> tempfile::TempDir {
    let directory =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/wp7-checks");
    std::fs::create_dir_all(&directory).unwrap();
    tempfile::Builder::new()
        .prefix("local-")
        .tempdir_in(directory)
        .unwrap()
}

pub(super) fn observe(sequence: u64) -> serde_json::Value {
    let rows = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1)))
        .unwrap()
        .projection
        .ui_window
        .count
        .min(baseline::UI_DEFAULT_ROWS);
    json!({ "requestSequence": sequence, "root": "root-test", "directory": { "kind": "root" },
        "interest": "visibleDirectory", "activation": "preserveActivation",
        "query": { "sort": "sourceOrder" }, "freshness": "cachedAllowed", "windowRows": rows,
        "pins": { "selected": [], "expanded": [] } })
}

#[derive(Clone)]
struct NoRemoteAccess;
impl BrowserMountAccess for NoRemoteAccess {
    async fn reacquire(
        &self,
        _: crate::connection_registry::SessionAccessIntent,
    ) -> Result<AccessLease, crate::connection_registry::ConnectionAuthorityError> {
        panic!("canceled preparation must not acquire credentials")
    }
    async fn configuration(
        &self,
        _: &str,
    ) -> Result<
        (
            crate::connection_registry::MountedRootProjection,
            crate::connection_registry::ConnectionProjection,
        ),
        BrowserCommandRefusal,
    > {
        panic!("canceled preparation must not consult source configuration")
    }
    async fn acquire(
        &self,
        _: crate::connection_registry::AccessIntent,
    ) -> Result<AccessLease, crate::connection_registry::ConnectionAuthorityError> {
        panic!("canceled preparation must not acquire credentials")
    }
}

#[tokio::test]
async fn canceled_queued_preparation_remains_paid_until_it_exits() {
    let browser = service();
    let document = browser.document();
    let blocked = browser.initializing.lock().await;
    let before = browser.runtime.scheduler.usage().tasks;
    let permit = browser.reserve_preparation(&document).unwrap();
    let stop = permit.stop_handle();
    let process = Arc::new(crate::ProcessWorkbenchRuntime::default());
    let workbench = Arc::new(process.create_workbench("fixture-window").unwrap());
    let pending = browser.clone();
    let task = tokio::spawn(async move {
        pending
            .prepare_source(
                workbench,
                document,
                "root-test".into(),
                true,
                &NoRemoteAccess,
                &permit,
            )
            .await
    });
    tokio::task::yield_now().await;
    stop.stop();
    assert!(!task.is_finished());
    assert_eq!(browser.runtime.scheduler.usage().tasks, before + 1);
    drop(blocked);
    assert!(matches!(
        task.await.unwrap(),
        Err(BrowserCommandRefusal::Unavailable {
            issue: BrowserIssue {
                code: BrowserErrorCode::Cancelled,
                ..
            }
        })
    ));
    assert_eq!(browser.runtime.scheduler.usage().tasks, before);
}

#[test]
fn preparation_queue_uses_the_shared_policy_task_cap() {
    let browser = service();
    let document = browser.document();
    let policy = browser.runtime.scheduler.policy().scheduler;
    let cap = policy
        .per_root
        .tasks
        .min(policy.per_connection.tasks)
        .min(policy.per_window.tasks)
        .min(policy.process.tasks);
    let mut permits = Vec::new();
    for _ in 0..=cap {
        if let Ok(permit) = browser.reserve_preparation(&document) {
            permits.push(permit);
        }
    }
    assert!(!permits.is_empty());
    assert!(permits.len() <= cap as usize);
    assert!(browser.reserve_preparation(&document).is_err());
    drop(permits);
    assert!(browser.reserve_preparation(&document).is_ok());
}

pub(super) fn outcome(receipt: BrowserCommandReceipt) -> BrowserReceiptOutcome {
    match receipt {
        BrowserCommandReceipt::Sequenced { outcome, .. } => outcome,
        other => panic!("{other:?}"),
    }
}

fn observed(receipt: BrowserCommandReceipt) -> BrowserViewRef {
    match outcome(receipt) {
        BrowserReceiptOutcome::Observed { view } => view,
        other => panic!("{other:?}"),
    }
}

pub(super) async fn local(browser: &ApplicationBrowser, path: &std::path::Path) -> BrowserDocument {
    let document = browser.document();
    browser.select_root(&document, "root-test").unwrap();
    browser
        .install_local(
            &document,
            "root-test",
            path.canonicalize().unwrap(),
            browser.preparation_version(),
        )
        .await
        .unwrap();
    document
}

fn sink() -> BrowserEventSink {
    Arc::new(|_| true)
}

#[tokio::test]
async fn observation_updates_retain_the_original_channel_sender() {
    let directory = fixture();
    let browser = service();
    let document = local(&browser, directory.path()).await;
    let original = sink();
    let view = observed(browser.command(
        &document,
        BrowserCommandKind::Observe,
        &observe(1),
        Some(original.clone()),
        Ok(()),
    ));
    let mut update = observe(2);
    update["existing"] = serde_json::to_value(view).unwrap();
    update["directory"] = json!({"kind":"existingObservation"});
    observed(browser.command(
        &document,
        BrowserCommandKind::Observe,
        &update,
        None,
        Ok(()),
    ));
    assert!(Arc::ptr_eq(
        &browser.state.lock().unwrap().subscriptions[0].sink,
        &original
    ));
}

#[tokio::test]
async fn b13_leases_are_independent_and_cross_window_references_refuse() {
    let directory = fixture();
    let browser = service();
    let document = local(&browser, directory.path()).await;
    let a = observed(browser.command(
        &document,
        BrowserCommandKind::Observe,
        &observe(1),
        Some(sink()),
        Ok(()),
    ));
    let b = observed(browser.command(
        &document,
        BrowserCommandKind::Observe,
        &observe(2),
        Some(sink()),
        Ok(()),
    ));
    assert_ne!(a.lease, b.lease);
    assert_eq!(
        outcome(browser.command(
            &document,
            BrowserCommandKind::Release,
            &json!({"requestSequence":3,"view":a}),
            None,
            Ok(())
        )),
        BrowserReceiptOutcome::Released
    );
    assert_eq!(browser.state.lock().unwrap().subscriptions.len(), 1);
    let peer = service();
    let peer_document = local(&peer, directory.path()).await;
    assert!(matches!(
        outcome(peer.command(
            &peer_document,
            BrowserCommandKind::Release,
            &json!({"requestSequence":1,"view":b}),
            None,
            Ok(())
        )),
        BrowserReceiptOutcome::Refused {
            refusal: BrowserCommandRefusal::UnknownLease
        }
    ));
    assert_eq!(browser.state.lock().unwrap().subscriptions[0].view, b);
}

#[tokio::test]
async fn reload_fences_old_commands_and_retires_all_interests() {
    let directory = fixture();
    let browser = service();
    let document = local(&browser, directory.path()).await;
    browser.command(
        &document,
        BrowserCommandKind::Observe,
        &observe(1),
        Some(sink()),
        Ok(()),
    );
    browser.replace_document();
    assert!(browser.state.lock().unwrap().subscriptions.is_empty());
    assert!(matches!(
        outcome(browser.command(
            &document,
            BrowserCommandKind::Observe,
            &observe(2),
            Some(sink()),
            Ok(())
        )),
        BrowserReceiptOutcome::Refused {
            refusal: BrowserCommandRefusal::OwnerEpochGone
        }
    ));
    let current = local(&browser, directory.path()).await;
    observed(browser.command(
        &current,
        BrowserCommandKind::Observe,
        &observe(1),
        Some(sink()),
        Ok(()),
    ));
}

#[tokio::test]
async fn owner_fields_and_non_gesture_foreground_interest_are_refused() {
    let directory = fixture();
    let browser = service();
    let document = local(&browser, directory.path()).await;
    for field in ["owner", "windowId", "documentEpoch"] {
        let mut forged = observe(1);
        forged[field] = json!("another-window");
        assert!(matches!(
            browser.preflight(&document, BrowserCommandKind::Observe, &forged),
            Err(BrowserCommandRefusal::InvalidRequest)
        ));
    }
    let mut forged = observe(1);
    forged["interest"] = json!("foregroundDirect");
    assert!(matches!(
        browser.preflight(&document, BrowserCommandKind::Observe, &forged),
        Err(BrowserCommandRefusal::InvalidRequest)
    ));
    assert!(
        browser
            .preflight(&document, BrowserCommandKind::Gesture, &observe(1))
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn replay_does_not_duplicate_leases_and_native_refusal_is_a_receipt() {
    let directory = fixture();
    let browser = service();
    let document = local(&browser, directory.path()).await;
    let request = observe(1);
    let a = browser.command(
        &document,
        BrowserCommandKind::Observe,
        &request,
        Some(sink()),
        Ok(()),
    );
    let b = browser.command(
        &document,
        BrowserCommandKind::Observe,
        &request,
        Some(sink()),
        Err(BrowserCommandRefusal::InvalidRequest),
    );
    assert_eq!(a, b);
    assert_eq!(browser.state.lock().unwrap().subscriptions.len(), 1);
    let denied = browser.command(
        &document,
        BrowserCommandKind::Observe,
        &observe(2),
        Some(sink()),
        Err(unavailable(BrowserErrorCode::CredentialUnavailable)),
    );
    assert!(matches!(
        outcome(denied),
        BrowserReceiptOutcome::Refused {
            refusal: BrowserCommandRefusal::Unavailable {
                issue: BrowserIssue {
                    code: BrowserErrorCode::CredentialUnavailable,
                    ..
                }
            }
        }
    ));
}

#[tokio::test]
async fn owner_lease_count_never_exceeds_policy_when_receipts_are_lost() {
    let directory = fixture();
    let browser = service();
    let document = local(&browser, directory.path()).await;
    let cap = browser
        .runtime
        .scheduler
        .policy()
        .projection
        .directories
        .count;
    let mut accepted = 0;
    for n in 1..=cap + 1 {
        if matches!(
            outcome(browser.command(
                &document,
                BrowserCommandKind::Observe,
                &observe(n as u64),
                Some(sink()),
                Ok(())
            )),
            BrowserReceiptOutcome::Observed { .. }
        ) {
            accepted += 1;
        }
    }
    assert_eq!(
        accepted, cap,
        "the proposed directory count must be reachable for cached empty observations"
    );
    assert_eq!(browser.state.lock().unwrap().subscriptions.len(), accepted);
    browser.replace_document();
    assert!(browser.state.lock().unwrap().subscriptions.is_empty());
}

#[tokio::test]
async fn rebinding_fences_source_work_until_a_gesture_and_keeps_old_lease() {
    let directory = fixture();
    let browser = service();
    let document = local(&browser, directory.path()).await;
    let view = observed(browser.command(
        &document,
        BrowserCommandKind::Observe,
        &observe(1),
        Some(sink()),
        Ok(()),
    ));
    browser.configuration_changed();
    assert!(!browser.needs_source(&document, "root-test", false));
    assert!(browser.needs_source(&document, "root-test", true));
    assert_eq!(browser.state.lock().unwrap().subscriptions[0].view, view);
    let mut update = observe(2);
    update["existing"] = serde_json::to_value(view).unwrap();
    update["directory"] = json!({"kind":"existingObservation"});
    assert!(matches!(
        outcome(browser.command(
            &document,
            BrowserCommandKind::Observe,
            &update,
            Some(sink()),
            Ok(())
        )),
        BrowserReceiptOutcome::Refused {
            refusal: BrowserCommandRefusal::StaleDirectoryBinding
        }
    ));
}

#[tokio::test]
async fn close_during_local_preparation_cannot_publish_a_new_root() {
    let directory = fixture();
    let browser = service();
    let document = browser.document();
    browser.select_root(&document, "root-test").unwrap();
    browser.remove_root("root-test");
    assert!(
        browser
            .install_local(
                &document,
                "root-test",
                directory.path().canonicalize().unwrap(),
                browser.preparation_version()
            )
            .await
            .is_err()
    );
    assert!(browser.state.lock().unwrap().engine.is_none());
}
