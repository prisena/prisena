//! Container changes must preserve the real core's window, evidence and funding rules.
use super::*;
fn names(projection: &Projection) -> Vec<String> {
    projection
        .rows
        .iter()
        .map(|row| row.wire.name.display.clone())
        .collect()
}

// Apply and acknowledge the actual Delivery events, including status-only
// updates while the one-row viewport remains on the previous entry.
fn drain(
    browser: &mut StorageBrowser<Arc<Fake>>,
    view: &BrowserViewRef,
    sequence: &mut u64,
    entries: &mut Vec<BrowserEntry>,
    status: &mut Option<BrowserViewStatus>,
) {
    while let Some(event) = browser.next_event(&owner(1), view).unwrap() {
        let acknowledge = match event.body {
            BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::Complete { window },
            } => {
                *entries = window.entries;
                *status = Some(window.status);
                true
            }
            BrowserEventBody::Patch { patch } => {
                for removal in patch.removals {
                    entries.retain(|entry| entry.display_id != removal.display_id);
                }
                for entry in patch.upserts {
                    entries.retain(|old| old.display_id != entry.display_id);
                    entries.push(entry);
                }
                entries.retain(|entry| patch.order.contains(&entry.display_id));
                entries
                    .sort_by_key(|entry| patch.order.iter().position(|id| *id == entry.display_id));
                *status = Some(patch.status);
                true
            }
            BrowserEventBody::Status { status: update } => {
                let acknowledge = update.committed_view.is_some();
                *status = Some(update.state);
                acknowledge
            }
            other => panic!("one-row window should not segment or reset: {other:?}"),
        };
        if acknowledge {
            let receipt = browser.command(
                &owner(1),
                Command::Ack(BrowserAckRequest {
                    request_sequence: *sequence,
                    view: view.clone(),
                    sequence: event.sequence,
                }),
            );
            *sequence += 1;
            assert!(matches!(
                receipt,
                BrowserCommandReceipt::Sequenced {
                    outcome: BrowserReceiptOutcome::Acknowledged { .. },
                    ..
                }
            ));
        }
    }
}

#[tokio::test]
async fn resident_ring_forward_windows_survive_more_than_two_resident_cycles() {
    let mut driver = fake(true);
    Arc::get_mut(&mut driver).unwrap().total = 9;
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(projection) = &mut policy.projection {
        projection.resident.count = 2;
        projection.pinned.count = 1;
        projection.ui_window.count = 1;
    }
    let process_cap = Policy::resolve(&policy).unwrap().scheduler.process;
    let mut browser =
        StorageBrowser::new(Arc::new(driver.clone()), driver.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let Command::Observe(mut request) = observe(1) else {
        unreachable!()
    };
    request.window_rows = 1;
    let view = observed(browser.command(&owner(1), Command::Observe(request)));
    let mut sequence = 2;
    let mut entries = Vec::new();
    let mut status = None;
    let mut resident_capacity = None;
    // The fake replaces only source I/O. One release per entry keeps the
    // current viewport ahead of reclamation, exactly as a consuming client.
    for index in 0..9 {
        driver.gate.notify_one();
        let expected = format!("name-{index}");
        for _ in 0..128 {
            browser.poll().unwrap();
            tokio::task::yield_now().await;
            if browser
                .view(&owner(1), &view)
                .unwrap()
                .0
                .find(&entry(&expected).key)
                .is_some()
            {
                break;
            }
        }
        let projection = browser.view(&owner(1), &view).unwrap().0;
        assert!(
            projection.find(&entry(&expected).key).is_some(),
            "missing {expected}"
        );
        assert!(projection.rows.len() <= 2);
        if index == 1 {
            resident_capacity = Some(projection.rows.capacity());
        } else if index > 1 {
            assert_eq!(Some(projection.rows.capacity()), resident_capacity);
        }
        assert!(super::super::scheduler::fits(
            browser.stats().resources,
            process_cap
        ));
        drain(
            &mut browser,
            &view,
            &mut sequence,
            &mut entries,
            &mut status,
        );
        if index > 0 {
            page_next(
                &mut browser,
                &view,
                &mut sequence,
                status.as_ref().unwrap().navigation.next.clone().unwrap(),
            );
            drain(
                &mut browser,
                &view,
                &mut sequence,
                &mut entries,
                &mut status,
            );
        }
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.name.display.as_str())
                .collect::<Vec<_>>(),
            [expected.as_str()]
        );
        assert_eq!(
            status.as_ref().unwrap().navigation.relocation,
            BrowserRelocation::RetainedOnly
        );
    }
    assert_eq!(
        names(browser.view(&owner(1), &view).unwrap().0),
        ["name-7", "name-8"]
    );
    driver.gate.notify_one();
    pump(&mut browser, 128).await;
    drain(
        &mut browser,
        &view,
        &mut sequence,
        &mut entries,
        &mut status,
    );
    assert!(matches!(
        status.unwrap().coverage.traversal,
        BrowserTraversal::CompletedTraversal { .. }
    ));
    assert_eq!(driver.prepares.load(Ordering::SeqCst), 1);
}

#[test]
fn resident_ring_preserves_pins_raw_facet_order_and_per_entry_refusal() {
    let d = directory();
    let mut projection = Projection::new(d.clone(), Policy::resolve(&fixture_policy()).unwrap());
    let put = |projection: &mut Projection, name: &str, facet: BrowserFacet, time: u64| {
        let mut value = entry(name);
        value.key.facet = facet;
        projection
            .apply(value, evidence(&d, time, time), None, Tick(time))
            .unwrap()
    };
    for n in 0..4 {
        put(
            &mut projection,
            &format!("k{n:02}"),
            BrowserFacet::Object,
            n + 1,
        );
    }
    let first = projection.rows[0].wire.display_id.clone();
    projection
        .pin(&BrowserPins {
            focus: Some(first.clone()),
            ..pins()
        })
        .unwrap();
    for n in 4..20 {
        put(
            &mut projection,
            &format!("k{n:02}"),
            BrowserFacet::Object,
            n + 1,
        );
        assert_eq!(
            names(&projection),
            [
                "k00".to_owned(),
                format!("k{:02}", n - 2),
                format!("k{:02}", n - 1),
                format!("k{n:02}")
            ]
        );
        assert!(projection.by_id(&first).unwrap().pinned);
    }
    put(&mut projection, "k01", BrowserFacet::Object, 30);
    let object = projection.rows[1].wire.display_id.clone();
    projection
        .pin(&BrowserPins {
            focus: Some(first),
            selected: vec![object],
            ..pins()
        })
        .unwrap();
    put(&mut projection, "k01", BrowserFacet::Prefix, 31);
    assert_eq!(
        projection
            .rows
            .iter()
            .map(|row| (row.wire.name.display.as_str(), row.wire.facet))
            .collect::<Vec<_>>(),
        [
            ("k00", BrowserFacet::Object),
            ("k01", BrowserFacet::Object),
            ("k01", BrowserFacet::Prefix),
            ("k19", BrowserFacet::Object)
        ]
    );
    let before = projection
        .rows
        .iter()
        .map(|row| (row.native.clone(), row.wire.clone(), row.evidence.clone()))
        .collect::<Vec<_>>();
    let mut duplicate = entry("k01");
    duplicate.key.facet = BrowserFacet::Prefix;
    assert_eq!(
        projection
            .apply(duplicate, evidence(&d, 31, 31), None, Tick(31))
            .unwrap(),
        Applied::Ignored
    );
    let mut invalid = entry("rejected");
    invalid.etag = Some("x".repeat(1025));
    assert_eq!(
        projection
            .apply(invalid, evidence(&d, 32, 32), None, Tick(32))
            .unwrap_err()
            .code,
        BrowserErrorCode::Protocol
    );
    assert_eq!(
        projection
            .rows
            .iter()
            .map(|row| (row.native.clone(), row.wire.clone(), row.evidence.clone()))
            .collect::<Vec<_>>(),
        before,
        "a duplicate or invalid later entry must not pre-evict any retained evidence"
    );
    let mut negative = projection.rows[2].evidence.clone();
    negative.interval = ObservationInterval {
        start: Tick(33),
        end: Tick(34),
    };
    assert!(
        projection
            .withdraw(
                &projection.rows[2].native.key.clone(),
                negative,
                BrowserRemovalReason::AbsentInAuthorizedView,
                Tick(34)
            )
            .unwrap()
    );
    assert!(!projection.rows[2].visible);
    assert_eq!(projection.counts(), (4, 2, 1));
}

#[tokio::test]
async fn resident_ring_quotes_track_metadata_recognition_and_original_funding_failure() {
    let driver = fake(false);
    // This fake uses the directory-only path_child_locator for recognition.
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
    let work = browser.next_recognition(&owner(1), &view).unwrap().unwrap();
    let old_bytes = browser.view(&owner(1), &view).unwrap().0.bytes();
    let candidate = || {
        let mut format_id = String::with_capacity(128);
        format_id.push_str("parquet");
        BrowserRecognition::Candidates {
            candidates: vec![BrowserFormatCandidate {
                format_id,
                callability: BrowserQualificationState::Unknown,
            }],
        }
    };
    browser.test_fail_next_lease_funding();
    assert!(
        browser
            .commit_recognition(&owner(1), &work, candidate())
            .is_err()
    );
    assert_eq!(browser.view(&owner(1), &view).unwrap().0.bytes(), old_bytes);
    assert!(matches!(
        browser
            .view(&owner(1), &view)
            .unwrap()
            .0
            .by_id(&work.entry.display)
            .unwrap()
            .wire
            .recognition,
        BrowserRecognition::Unknown
    ));
    browser
        .commit_recognition(&owner(1), &work, candidate())
        .unwrap();
    let recognized = browser.view(&owner(1), &view).unwrap().0.bytes();
    assert!(recognized > old_bytes);
    browser.set_recognition_rules([9; 32]).unwrap();
    assert_eq!(browser.view(&owner(1), &view).unwrap().0.bytes(), old_bytes);
    let projection = browser.test_projection_mut(&owner(1), &view);
    let mut observation = projection
        .by_id(&work.entry.display)
        .unwrap()
        .evidence
        .clone();
    observation.interval = ObservationInterval {
        start: Tick(100),
        end: Tick(100),
    };
    observation.native_sequence = NativeObservationSequence(100);
    observation.entry_generation = None;
    let mut newer = projection
        .by_id(&work.entry.display)
        .unwrap()
        .native
        .clone();
    newer.etag = Some("metadata".repeat(32));
    projection
        .apply(newer, observation, None, Tick(100))
        .unwrap();
    assert!(projection.bytes() > old_bytes);
    projection.change_capability(CapabilityEpoch(2));
}
