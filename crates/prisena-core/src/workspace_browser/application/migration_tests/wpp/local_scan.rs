//! One finite Local Driver + Core experiment. Only the Driver scan ceiling is
//! raised; every Browser policy value stays at proposed_v1. This is not the
//! application install path, native UI acceptance, or a proposed production cap.
use super::usage::Usage;
use super::*;
use crate::workspace_browser::browser::{Command, RootRegistration, StorageBrowser};
use crate::workspace_browser::driver::local::{LocalBudget, LocalDriver, LocalLimits};
use std::time::Instant;

const EXPERIMENT_SCAN_ENTRIES: usize = 1_000_000;
const WATCHDOG: Duration = Duration::from_secs(120);

pub(super) async fn child() -> Value {
    let path = PathBuf::from(std::env::var_os("PRISENA_WPP_PATH").unwrap()).join("items");
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let proposal = BrowserPolicy::proposed_v1(PolicyEpoch(1));
    let policy = Policy::resolve(&proposal).unwrap();
    let mut limits = LocalLimits::proposed_v1(&policy);
    let production_scan_entries = limits.scan_entries;
    limits.scan_entries = EXPERIMENT_SCAN_ENTRIES;
    let owner = NativeOwner {
        window: OwnerId(next_id().unwrap()),
        document: OwnerDocumentEpoch(1),
    };
    let root = BrowserRootId("wp13-local-scan".into());
    let mount = MountAuthorityEpoch(next_id().unwrap());
    let budget = LocalBudget::new(policy.scheduler.per_root);
    #[cfg(feature = "storage-browser-measurements")]
    let heap_baseline = crate::wp7_measurement_allocator::start();
    #[cfg(feature = "storage-browser-measurements")]
    prisena_format_plugin_host::storage_browser_measurements::start();
    let before = Usage::now();
    let started = Instant::now();
    let driver = Arc::new(
        LocalDriver::open(
            &path,
            owner.clone(),
            root.clone(),
            mount,
            limits,
            budget.clone(),
            Arc::new(directory_epoch),
            clock.clone(),
        )
        .await
        .unwrap(),
    );
    let scheduler = Scheduler::new(policy, clock.now());
    let mut core =
        StorageBrowser::with_scheduler(driver.clone(), clock, scheduler.clone()).unwrap();
    core.register_owner(owner.clone()).unwrap();
    core.register_root(RootRegistration {
        window: owner.window,
        root: root.clone(),
        mount_epoch: mount,
        locator: Vec::new(),
        binding: None,
        acquisition: BrowserLeaseAcquisition::NoCredential,
        calibration: BrowserCalibrationMode::ExplicitAndManualOnly,
        activated: true,
    })
    .unwrap();
    let mut sequence = 1;
    let receipt = core.command(
        &owner,
        Command::Observe(Box::new(BrowserObserveRequest {
            request_sequence: sequence,
            existing: None,
            root: root.clone(),
            directory: BrowserDirectoryRef::Root,
            interest: BrowserInterest::ForegroundDirect,
            activation: BrowserActivationIntent::PreserveActivation,
            query: BrowserQuery {
                sort: BrowserSort::SourceOrder,
                name_filter: None,
            },
            freshness: BrowserFreshnessDemand::CachedAllowed,
            window_rows: 500,
            pins: BrowserPins {
                focus: None,
                selected: Vec::new(),
                expanded: Vec::new(),
                range: None,
            },
        })),
    );
    let BrowserCommandReceipt::Sequenced {
        outcome: BrowserReceiptOutcome::Observed { mut view },
        ..
    } = receipt
    else {
        panic!("observe: {receipt:?}");
    };
    let mut status: Option<BrowserViewStatus> = None;
    let mut staged = None;
    let mut advances = 0usize;
    let mut max_rows = 0usize;
    let mut max_accounted = 0usize;
    let mut first_window_ms = None;
    let mut idle_turns = 0;
    let mut watchdog_reached = false;
    loop {
        core.poll().unwrap();
        while let Some(event) = core.next_event(&owner, &view).unwrap() {
            let ack = match event.body {
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Complete { window },
                } => {
                    status = Some(window.status);
                    true
                }
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Begin { status, .. },
                } => {
                    staged = Some(status);
                    false
                }
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::End { .. },
                } => {
                    status = staged.take();
                    true
                }
                BrowserEventBody::Patch { patch } => {
                    status = Some(patch.status);
                    true
                }
                BrowserEventBody::Status { status: update } => {
                    let ack = update.committed_view.is_some();
                    status = Some(update.state);
                    ack
                }
                BrowserEventBody::ResetRequired { reset } => {
                    panic!("unexpected experiment reset: {reset:?}")
                }
                _ => false,
            };
            if ack {
                view.epoch = event.epoch;
                sequence += 1;
                core.command(
                    &owner,
                    Command::Ack(BrowserAckRequest {
                        request_sequence: sequence,
                        view: view.clone(),
                        sequence: event.sequence,
                    }),
                );
            }
        }
        let (projection, _, _) = core.view(&owner, &view).unwrap();
        max_rows = max_rows.max(projection.rows.len());
        max_accounted = max_accounted.max(projection.bytes());
        if !projection.rows.is_empty() {
            first_window_ms.get_or_insert(started.elapsed().as_secs_f64() * 1000.0);
        }
        if let Some(cursor) = status.as_ref().and_then(|s| s.navigation.next.clone()) {
            sequence += 1;
            let receipt = core.command(
                &owner,
                Command::Advance(BrowserAdvanceRequest {
                    request_sequence: sequence,
                    view: view.clone(),
                    intent: BrowserAdvanceIntent::Next { cursor },
                }),
            );
            assert!(
                matches!(
                    receipt,
                    BrowserCommandReceipt::Sequenced {
                        outcome: BrowserReceiptOutcome::Advanced { .. },
                        ..
                    }
                ),
                "advance: {receipt:?}"
            );
            advances += 1;
            status = None;
            idle_turns = 0;
        } else if core.stats().running == 0 && status.is_some() {
            idle_turns += 1;
            if idle_turns >= 3 {
                break;
            }
        } else {
            idle_turns = 0;
        }
        if started.elapsed() >= WATCHDOG || advances >= 4000 {
            watchdog_reached = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let elapsed = started.elapsed();
    let (projection, reconcile, _) = core.view(&owner, &view).unwrap();
    let rows = projection.rows.len();
    let bytes = projection.bytes();
    #[cfg_attr(not(feature = "storage-browser-measurements"), allow(unused_mut))]
    let mut record = json!({
        "scope": "Local Driver + Core; no ApplicationBrowser install, Channel, FSEvents or WebView",
        "production_policy_unchanged": true, "only_driver_scan_cap_changed": true,
        "production_scan_entries": production_scan_entries, "test_scan_entries": EXPERIMENT_SCAN_ENTRIES,
        "slice": { "wall_ms": policy.slice.wall.as_millis(), "entries": policy.slice.entries,
            "batches": policy.slice.batches, "source_bytes": policy.slice.source_bytes,
            "logical_requests": policy.slice.logical_requests, "physical_attempts": policy.slice.physical_attempts },
        "first_window_ms": first_window_ms, "elapsed_ms": elapsed.as_secs_f64() * 1000.0,
        "advances_of_500": advances, "consumer_stopped": watchdog_reached, "consumer_watchdog_ms": WATCHDOG.as_millis(), "advance_limit": 4000,
        "observed_entries": reconcile.coverage.observed_entries, "traversal": reconcile.coverage.traversal,
        "progress": reconcile.coverage.progress, "resident_rows": rows, "resident_accounted_bytes": bytes,
        "peak_resident_rows": max_rows, "peak_resident_accounted_bytes": max_accounted,
        "accounted_bytes_per_resident_row": bytes as f64 / rows.max(1) as f64,
        "driver_peak_paid_bytes": budget.snapshot().1.bytes,
    });
    #[cfg(feature = "storage-browser-measurements")]
    {
        record["core_peak_reserved_bytes"] = json!(scheduler.peak_reserved_bytes());
        let io = prisena_format_plugin_host::storage_browser_measurements::finish();
        record["local_io"] = json!({ "directory_opens": io.directory_opens, "read_calls": io.read_calls,
            "entries": io.entries, "stat_calls": io.stat_calls, "volume_queries": io.volume_queries,
            "type_queries": io.type_queries, "bulk_byte_scope": "separate raw DirectoryStream traversal record" });
        record["heap"] = json!({ "baseline_bytes": heap_baseline, "peak_bytes": crate::wp7_measurement_allocator::peak(),
            "scope": "Rust requested allocations; no physical RSS proof" });
    }
    let after = Usage::now();
    record["process"] = after.since(&before, elapsed.as_secs_f64());
    record["peaks"] = after.peaks();
    core.remove_root(owner.window, &root);
    core.retire_owner(&owner);
    let cleanup_started = Instant::now();
    while core.stats().running != 0 && cleanup_started.elapsed() < Duration::from_secs(10) {
        core.poll().unwrap();
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    record["cleanup"] = json!({ "running": core.stats().running, "quarantined": core.stats().quarantined,
        "elapsed_ms": cleanup_started.elapsed().as_secs_f64() * 1000.0 });
    assert_eq!(
        core.stats().running,
        0,
        "all experiment runners actually exit"
    );
    record
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "WP13-M finite test-only 1M Local scan ceiling; real Driver/Core, unchanged Browser policy"]
async fn wpp_local_extended_scan() {
    let load_before = machine_load();
    let parent = local_fixture(EXPERIMENT_SCAN_ENTRIES);
    let record = super::child(
        "local-extended-scan",
        vec![("PRISENA_WPP_PATH", parent.display().to_string())],
    )
    .await;
    println!("WPP_LOCAL_EXTENDED_SCAN {record}");
    let child_succeeded = record.get("child_failed").is_none();
    write_raw(
        "local-extended-scan",
        &[
            json!({"meta": { "profile": profile(), "heap_feature": heap_feature(),
        "load_before": load_before, "load_after": machine_load() }}),
            record,
        ],
    );
    assert!(
        child_succeeded,
        "Local scan experiment child failed; raw failure retained"
    );
}
