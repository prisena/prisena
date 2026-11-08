//! Real application/native-gesture route with memory-only HDFS protocol peers.
use super::*;
use crate::workspace_browser::wire::*;

#[derive(Default)]
struct Feed {
    entries: Vec<BrowserEntry>,
    status: Option<BrowserViewStatus>,
    view: Option<BrowserViewRef>,
}
async fn receive(scene: &mut Scene, events: &Mutex<Vec<BrowserEvent>>, feed: &mut Feed) {
    scene.browser.pump();
    let fresh = std::mem::take(&mut *events.lock().unwrap());
    for event in fresh {
        let view = BrowserViewRef {
            lease: event.lease,
            epoch: event.epoch,
        };
        feed.view = Some(view.clone());
        let acknowledge = match event.body {
            BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::Complete { window },
            } => {
                feed.entries = window.entries;
                feed.status = Some(window.status);
                true
            }
            BrowserEventBody::Patch { patch } => {
                for removal in patch.removals {
                    feed.entries
                        .retain(|entry| entry.display_id != removal.display_id);
                }
                for entry in patch.upserts {
                    feed.entries
                        .retain(|old| old.display_id != entry.display_id);
                    feed.entries.push(entry);
                }
                feed.entries
                    .retain(|entry| patch.order.contains(&entry.display_id));
                feed.entries
                    .sort_by_key(|entry| patch.order.iter().position(|id| id == &entry.display_id));
                feed.status = Some(patch.status);
                true
            }
            BrowserEventBody::Status { status } => {
                let acknowledge = status.committed_view.is_some();
                feed.status = Some(status.state);
                acknowledge
            }
            _ => panic!("the bounded 50-row test window must fit one event"),
        };
        if acknowledge {
            scene.sequence += 1;
            scene.browser.command(&scene.browser.document(), BrowserCommandKind::Ack,
                &serde_json::json!({"requestSequence":scene.sequence,"view":view,"sequence":event.sequence}), None, Ok(()));
        }
    }
    tokio::time::sleep(Duration::from_millis(1)).await;
}
fn limited(feed: &Feed) -> bool {
    feed.status.as_ref().is_some_and(|status| {
        status.coverage.observed_entries == 5000
            && matches!(
                status.coverage.progress,
                BrowserProgress::CoverageLimited {
                    reason: BrowserLimitReason::Entries,
                    ..
                }
            )
    })
}
async fn gesture(
    scene: &mut Scene,
    existing: Option<BrowserViewRef>,
    sink: Option<crate::workspace_browser::application::BrowserEventSink>,
) -> BrowserCommandReceipt {
    let document = scene.browser.document();
    let permit = scene.browser.reserve_preparation(&document).unwrap();
    let prepared = scene
        .browser
        .prepare_source(
            scene.owner.clone(),
            document.clone(),
            scene.root.clone(),
            true,
            &scene.registry,
            &permit,
        )
        .await;
    scene.sequence += 1;
    let mut request = serde_json::json!({"requestSequence":scene.sequence,"root":scene.root,
        "directory":{"kind":"root"},"interest":"visibleDirectory","activation":"activateForBrowsing",
        "query":{"sort":"sourceOrder"},"freshness":"explicitRetry","windowRows":50,
        "pins":{"selected":[],"expanded":[]}});
    if let Some(existing) = existing {
        request["existing"] = serde_json::to_value(existing).unwrap();
        request["directory"] = serde_json::json!({"kind":"existingObservation"});
    }
    scene.browser.command_deferred(
        &document,
        BrowserCommandKind::Gesture,
        &request,
        sink,
        prepared,
    )
}

#[test]
fn native_hdfs_explicit_refresh_restarts_limited_root_after_advancing_window() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {

        let names: Vec<String> = (0..5005).map(|i| format!("entry-{i:05}.parquet")).collect();
        let batches = names.chunks(1000).enumerate().map(|(index, chunk)| {
            Ok(listing(&chunk.iter().map(String::as_str).collect::<Vec<_>>(), (5005 - (index * 1000 + chunk.len())) as u32))
        }).collect();
        let mut scene = Scene::with_script(&host, false, script(Ok(bytes(1, &status("", true))), batches)).await;
        let events: Arc<Mutex<Vec<BrowserEvent>>> = Arc::default();
        let output = events.clone();
        let first = gesture(&mut scene, None, Some(Arc::new(move |event| { output.lock().unwrap().push(event); true }))).await;
        let BrowserCommandReceipt::Sequenced { outcome: BrowserReceiptOutcome::Observed { view }, .. } = first else { panic!("initial HDFS gesture refused"); };
        scene.browser.confirm_receipt(&scene.browser.document(), &view).unwrap();
        let mut feed = Feed::default();
        let until = Instant::now() + Duration::from_secs(5);
        while !limited(&feed) && Instant::now() < until { receive(&mut scene, &events, &mut feed).await; }
        assert!(limited(&feed), "initial real HDFS Driver did not reach 5000/Entries: {:?}", feed.status);
        assert_eq!(scene.reads().await, 1);
        assert_eq!(feed.entries.first().unwrap().name.display, "entry-00000.parquet");
        assert_eq!(feed.status.as_ref().unwrap().freshness.calibration_mode, BrowserCalibrationMode::ExplicitAndManualOnly);
        assert_eq!(feed.status.as_ref().unwrap().freshness.lease_acquisition, BrowserLeaseAcquisition::FreshPerOperation);
        scene.sequence += 1;
        let more = scene.browser.command(&scene.browser.document(), BrowserCommandKind::Advance,
            &serde_json::json!({"requestSequence":scene.sequence,"view":feed.view,
                "intent":{"kind":"next","cursor":feed.status.as_ref().unwrap().navigation.next}}), None, Ok(()));
        assert!(matches!(more, BrowserCommandReceipt::Sequenced { outcome: BrowserReceiptOutcome::Advanced { .. }, .. }));
        let until = Instant::now() + Duration::from_secs(2);
        while !feed.entries.first().is_some_and(|entry| entry.name.display == "entry-00050.parquet") && Instant::now() < until {
            receive(&mut scene, &events, &mut feed).await;
        }
        assert_eq!(feed.entries.first().unwrap().name.display, "entry-00050.parquet");
        assert_eq!(scene.reads().await, 1, "retained More must not reacquire");
        scene.sequence += 1;
        let passive = scene.browser.command(&scene.browser.document(), BrowserCommandKind::Observe,
            &serde_json::json!({"requestSequence":scene.sequence,"existing":feed.view,"root":scene.root,
                "directory":{"kind":"existingObservation"},"interest":"visibleDirectory","activation":"preserveActivation",
                "query":{"sort":"sourceOrder"},"freshness":"cachedAllowed","windowRows":50,
                "pins":{"selected":[],"expanded":[]}}), None, Ok(()));
        assert!(matches!(passive, BrowserCommandReceipt::Sequenced { outcome: BrowserReceiptOutcome::Observed { .. }, .. }));
        for _ in 0..20 { receive(&mut scene, &events, &mut feed).await; }
        assert_eq!(scene.reads().await, 1, "ordinary/manual-only observation must not restart the limited source");
        let refresh = gesture(&mut scene, feed.view.clone(), None).await;
        let until = Instant::now() + Duration::from_secs(2);
        loop {
            receive(&mut scene, &events, &mut feed).await;
            if scene.reads().await == 2 && limited(&feed)
                && scene.registry.backend.listing.as_ref().unwrap().list_calls.load(Ordering::SeqCst) == 10
                && feed.status.as_ref().is_some_and(|s| matches!(s.freshness.state, BrowserFreshnessState::Observed)) { break; }
            if Instant::now() >= until { break; }
        }
        let reads = scene.reads().await;
        let used = scene.registry.fixture.lock().await.authority
            .hdfs_kdc_budget("alice", &scene.request.connection_revision, HdfsAcquisitionKind::ForegroundDirect)
            .unwrap().used;
        let script = scene.registry.backend.listing.as_ref().unwrap();
        let opens = script.open_calls.load(Ordering::SeqCst);
        let listings = script.list_calls.load(Ordering::SeqCst);
        let first_pages = script.first_pages.lock().unwrap().clone();
        let first = feed.entries.first().map(|entry| entry.name.display.clone());
        let refusal = match refresh { BrowserCommandReceipt::Sequenced { outcome: BrowserReceiptOutcome::Refused { refusal }, .. } => Some(refusal), _ => None };
        println!("HDFS_REFRESH reads={reads} opens={opens} listings={listings} first={first:?} refusal={refusal:?} progress={:?} freshness={:?}",
            feed.status.as_ref().map(|s| &s.coverage.progress), feed.status.as_ref().map(|s| &s.freshness.state));
        scene.close().await;
        assert_eq!(reads, 2, "native explicit refresh must acquire a new original-Binding slice");
        assert_eq!(used, 2, "one original Host acquisition debit per actual Slice");
        assert_eq!((opens, listings), (2, 10));
        assert_eq!(first_pages, vec![Some("entry-00000.parquet".into()), Some("entry-00000.parquet".into())],
            "both Slice traversals use typed First with an empty startAfter, never an old ServerCursor");
        assert_eq!(first.as_deref(), Some("entry-00050.parquet"), "refresh preserves the retained viewport");
        assert!(limited(&feed));
    }).unwrap();
}

#[test]
fn native_hdfs_same_view_refresh_recovers_only_after_original_binding_check() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let mut scene = Scene::new(&host, false).await;
        // The actual acquisition path debits the original Host budget and
        // records this private KDC rejection. No Browser pause is injected.
        Arc::get_mut(&mut scene.registry.backend).unwrap().io.case = peer::Case::Error(24);
        let events: Arc<Mutex<Vec<BrowserEvent>>> = Arc::default();
        let output = events.clone();
        let first = gesture(
            &mut scene,
            None,
            Some(Arc::new(move |event| {
                output.lock().unwrap().push(event);
                true
            })),
        )
        .await;
        let BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Observed { view },
            ..
        } = first
        else {
            panic!("initial HDFS gesture refused");
        };
        scene
            .browser
            .confirm_receipt(&scene.browser.document(), &view)
            .unwrap();
        let mut feed = Feed::default();
        let paused = |feed: &Feed| {
            feed.status.as_ref().is_some_and(|status| {
                matches!(
                    &status.freshness.state, BrowserFreshnessState::Paused { issue }
                        if issue.code == BrowserErrorCode::Unauthorized
                )
            })
        };
        let until = Instant::now() + Duration::from_secs(3);
        while !paused(&feed) && Instant::now() < until {
            receive(&mut scene, &events, &mut feed).await;
        }
        assert!(
            paused(&feed),
            "real KDC failure must reach the retained view: {:?}",
            feed.status
        );
        assert_eq!(scene.reads().await, 1);
        assert_eq!(scene.registry.backend.io.calls.load(Ordering::SeqCst), 1);
        let original_view = feed.view.clone().unwrap();
        assert_eq!(original_view, view);
        let budget = scene
            .registry
            .fixture
            .lock()
            .await
            .authority
            .hdfs_kdc_budget(
                "alice",
                "revision.alice",
                HdfsAcquisitionKind::ForegroundDirect,
            )
            .unwrap();
        assert!(budget.auth_paused);
        assert_eq!(budget.used, 1);

        // Unlock is only a hint and cannot clear this native pause. Preserve
        // this first Unauthorized through Check so recovery cannot accidentally
        // depend on a previous retry replacing the issue with Cancelled.
        scene.browser.credentials_available();
        for _ in 0..30 {
            receive(&mut scene, &events, &mut feed).await;
        }
        assert_eq!(scene.reads().await, 1);
        let budget = scene
            .registry
            .fixture
            .lock()
            .await
            .authority
            .hdfs_kdc_budget(
                "alice",
                "revision.alice",
                HdfsAcquisitionKind::ForegroundDirect,
            )
            .unwrap();
        assert!(budget.auth_paused);
        assert_eq!(budget.used, 1);
        let script = scene.registry.backend.listing.as_ref().unwrap();
        assert_eq!(script.open_calls.load(Ordering::SeqCst), 0);
        assert_eq!(script.list_calls.load(Ordering::SeqCst), 0);

        // An actual same-Binding Connection Check uses the original registry,
        // vault and private acquisition/debit path with finite protocol peers.
        let mut check = scene.registry.fixture.lock().await.operation("alice");
        let check_account = check.account();
        let io = peer::Peer::new("alice");
        let nn = crate::connection_registry::hdfs_access::tests::TestNameNode::default();
        let result = check.run_with(&io, &nn).await.unwrap();
        assert_eq!(result.identity.connection_id, "alice");
        drop(result);
        assert!(check.drain().await.vault_owner_retired);
        drop(check);
        assert_retired(&check_account);
        assert_eq!(io.calls.load(Ordering::SeqCst), 2);
        assert_eq!(nn.calls.load(Ordering::SeqCst), 1);
        assert_eq!(scene.reads().await, 2);
        let budget = scene
            .registry
            .fixture
            .lock()
            .await
            .authority
            .hdfs_kdc_budget(
                "alice",
                "revision.alice",
                HdfsAcquisitionKind::ForegroundDirect,
            )
            .unwrap();
        assert!(!budget.auth_paused);
        assert_eq!(budget.used, 2);
        // Check alone does not initiate another listing or mint a gesture.
        for _ in 0..20 {
            receive(&mut scene, &events, &mut feed).await;
        }
        assert_eq!(scene.reads().await, 2);
        assert!(paused(&feed));

        // Reuse the exact original view: the first explicit Refresh after the
        // successful Check must reach the original Host budget and new Slice.
        let refresh = gesture(&mut scene, Some(original_view.clone()), None).await;
        let until = Instant::now() + Duration::from_secs(3);
        while !(scene.reads().await == 3
            && feed.entries.len() == 2
            && feed.status.as_ref().is_some_and(|status| {
                matches!(status.freshness.state, BrowserFreshnessState::Observed)
            }))
            && Instant::now() < until
        {
            receive(&mut scene, &events, &mut feed).await;
        }
        let reads = scene.reads().await;
        let budget = scene
            .registry
            .fixture
            .lock()
            .await
            .authority
            .hdfs_kdc_budget(
                "alice",
                "revision.alice",
                HdfsAcquisitionKind::ForegroundDirect,
            )
            .unwrap();
        let script = scene.registry.backend.listing.as_ref().unwrap();
        let calls = (
            script.open_calls.load(Ordering::SeqCst),
            script.list_calls.load(Ordering::SeqCst),
        );
        let same_view = feed.view == Some(original_view);
        scene.close().await;
        assert!(
            matches!(
                refresh,
                BrowserCommandReceipt::Sequenced {
                    outcome: BrowserReceiptOutcome::Observed { .. },
                    ..
                }
            ),
            "same-view Refresh refused: {refresh:?}"
        );
        assert_eq!(
            reads, 3,
            "the first same-view Refresh after Check must acquire one new original-Binding Slice"
        );
        assert_eq!(
            budget.used, 3,
            "failed browse, successful Check and refreshed Slice each debit once"
        );
        assert_eq!(budget.automatic_used, 0);
        assert_eq!(calls, (1, 1));
        assert_eq!(feed.entries.len(), 2);
        assert!(
            same_view,
            "recovery must preserve the original lease and epoch"
        );
    })
    .unwrap();
}

#[test]
fn native_hdfs_auth_paused_refresh_and_unrelated_check_cannot_acquire() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {

        let mut scene = Scene::new(&host, false).await;
        Arc::get_mut(&mut scene.registry.backend).unwrap().io.case = peer::Case::Error(24);
        let events: Arc<Mutex<Vec<BrowserEvent>>> = Arc::default();
        let output = events.clone();
        let receipt = gesture(&mut scene, None, Some(Arc::new(move |event| {
            output.lock().unwrap().push(event); true
        }))).await;
        let BrowserCommandReceipt::Sequenced { outcome: BrowserReceiptOutcome::Observed { view }, .. } = receipt else { panic!("initial gesture"); };
        scene.browser.confirm_receipt(&scene.browser.document(), &view).unwrap();
        let mut feed = Feed::default();
        let until = Instant::now() + Duration::from_secs(3);
        while !feed.status.as_ref().is_some_and(|s| matches!(&s.freshness.state,
            BrowserFreshnessState::Paused { issue } if issue.code == BrowserErrorCode::Unauthorized))
            && Instant::now() < until
        { receive(&mut scene, &events, &mut feed).await; }
        assert_eq!(scene.reads().await, 1);
        assert!(feed.status.as_ref().is_some_and(|s| matches!(&s.freshness.state,
            BrowserFreshnessState::Paused { issue } if issue.code == BrowserErrorCode::Unauthorized)));
        for _ in 0..2 {
            gesture(&mut scene, Some(view.clone()), None).await;
            for _ in 0..30 { receive(&mut scene, &events, &mut feed).await; }
            assert_eq!(scene.reads().await, 1, "AuthPaused must refuse before the vault");
        }
        // A different native Binding succeeds without changing Alice's pause.
        let mut check = scene.registry.fixture.lock().await.operation("bob");
        let account = check.account();
        let io = peer::Peer::new("bob");
        let nn = crate::connection_registry::hdfs_access::tests::TestNameNode::default();
        drop(check.run_with(&io, &nn).await.unwrap());
        assert!(check.drain().await.vault_owner_retired);
        drop(check);
        assert_retired(&account);
        assert_eq!(io.calls.load(Ordering::SeqCst), 2);
        assert_eq!(scene.reads().await, 2);
        gesture(&mut scene, Some(view), None).await;
        scene.browser.credentials_available();
        for _ in 0..30 { receive(&mut scene, &events, &mut feed).await; }
        let budget = scene.registry.fixture.lock().await.authority
            .hdfs_kdc_budget("alice", "revision.alice", HdfsAcquisitionKind::ForegroundDirect).unwrap();
        assert!(budget.auth_paused);
        assert_eq!(budget.used, 1, "refused refreshes cannot debit Alice's original budget");
        assert_eq!(budget.automatic_used, 0);
        assert_eq!(scene.reads().await, 2, "Bob's Check and unlock cannot recover Alice");
        assert_eq!(scene.registry.backend.io.calls.load(Ordering::SeqCst), 1);
        let script = scene.registry.backend.listing.as_ref().unwrap();
        assert_eq!(script.open_calls.load(Ordering::SeqCst), 0);
        assert_eq!(script.list_calls.load(Ordering::SeqCst), 0);
        scene.close().await;
    }).unwrap();
}

#[test]
fn native_hdfs_explicit_refresh_preserves_trust_and_revocation_vetoes() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        for (failure, code) in [
            (NnFailure::Protection, BrowserErrorCode::TrustChanged),
            (NnFailure::Revoked, BrowserErrorCode::Revoked),
        ] {
            let mut scene = Scene::with_script(&host, false, script(Err(failure), vec![])).await;
            let events: Arc<Mutex<Vec<BrowserEvent>>> = Arc::default();
            let output = events.clone();
            let receipt = gesture(
                &mut scene,
                None,
                Some(Arc::new(move |event| {
                    output.lock().unwrap().push(event);
                    true
                })),
            )
            .await;
            let BrowserCommandReceipt::Sequenced {
                outcome: BrowserReceiptOutcome::Observed { view },
                ..
            } = receipt
            else {
                panic!("initial gesture");
            };
            scene
                .browser
                .confirm_receipt(&scene.browser.document(), &view)
                .unwrap();
            let mut feed = Feed::default();
            let until = Instant::now() + Duration::from_secs(3);
            while !feed.status.as_ref().is_some_and(|s| {
                matches!(&s.freshness.state,
                BrowserFreshnessState::Paused { issue } if issue.code == code)
            }) && Instant::now() < until
            {
                receive(&mut scene, &events, &mut feed).await;
            }
            assert!(
                feed.status
                    .as_ref()
                    .is_some_and(|s| matches!(&s.freshness.state,
                BrowserFreshnessState::Paused { issue } if issue.code == code)),
                "{code:?}: {:?}",
                feed.status
            );
            assert_eq!(scene.reads().await, 1);
            gesture(&mut scene, Some(view), None).await;
            for _ in 0..30 {
                receive(&mut scene, &events, &mut feed).await;
            }
            assert_eq!(
                scene.reads().await,
                1,
                "{code:?} cannot enter fresh credential preparation"
            );
            let budget = scene
                .registry
                .fixture
                .lock()
                .await
                .authority
                .hdfs_kdc_budget(
                    "alice",
                    "revision.alice",
                    HdfsAcquisitionKind::ForegroundDirect,
                )
                .unwrap();
            assert_eq!(budget.used, 1);
            let script = scene.registry.backend.listing.as_ref().unwrap();
            assert_eq!(script.open_calls.load(Ordering::SeqCst), 1);
            assert_eq!(script.list_calls.load(Ordering::SeqCst), 0);
            scene.close().await;
        }
    })
    .unwrap();
}
