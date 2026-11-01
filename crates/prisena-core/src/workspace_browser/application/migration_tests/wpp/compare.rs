//! Legacy RootSource versus the Storage Browser adapter, one isolated child
//! per cohort: first display, recognition before Open, paging, Refresh and
//! Expand, with whole-process CPU/footprint and (feature) Rust heap and Local
//! call counts. Local uses real directories; S3 the loopback fake bucket.
use super::client::Client;
use super::s3_fake::FakeBucket;
use super::usage::Usage;
use super::*;
use std::time::Instant;

const ROWS: usize = baseline::UI_DEFAULT_ROWS;
/// Twelve Show More steps cross the S3 Driver's first 500-entry native page.
const PAGES: usize = 12;
const LIMIT: Duration = Duration::from_secs(90);

struct Instruments {
    usage: Usage,
    started: Instant,
    #[cfg(feature = "storage-browser-measurements")]
    heap_baseline: usize,
}

fn begin() -> Instruments {
    #[cfg(feature = "storage-browser-measurements")]
    let heap_baseline = crate::wp7_measurement_allocator::start();
    #[cfg(feature = "storage-browser-measurements")]
    prisena_format_plugin_host::storage_browser_measurements::start();
    Instruments {
        usage: Usage::now(),
        started: Instant::now(),
        #[cfg(feature = "storage-browser-measurements")]
        heap_baseline,
    }
}

fn finish(instruments: Instruments, record: &mut serde_json::Map<String, Value>) {
    let seconds = instruments.started.elapsed().as_secs_f64();
    let usage = Usage::now();
    record.insert("process".into(), usage.since(&instruments.usage, seconds));
    record.insert("peaks".into(), usage.peaks());
    #[cfg(feature = "storage-browser-measurements")]
    {
        let calls = prisena_format_plugin_host::storage_browser_measurements::finish();
        record.insert(
            "heap".into(),
            json!({"baseline_bytes": instruments.heap_baseline,
                "peak_bytes": crate::wp7_measurement_allocator::peak()}),
        );
        record.insert(
            "local_calls".into(),
            json!({"directory_opens": calls.directory_opens, "read_calls": calls.read_calls,
                "entries": calls.entries, "stat_calls": calls.stat_calls,
                "volume_queries": calls.volume_queries, "type_queries": calls.type_queries}),
        );
    }
}

fn milliseconds(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name}"))
}

/// One timed step: its duration and wall-clock window for request attribution.
struct Step {
    name: &'static str,
    started: Instant,
    from_us: u64,
}

impl Step {
    fn start(name: &'static str) -> Self {
        Self {
            name,
            started: Instant::now(),
            from_us: unix_us(),
        }
    }
    fn end(self, steps: &mut Vec<Value>) -> f64 {
        let ms = milliseconds(self.started);
        steps.push(
            json!({"step": self.name, "ms": ms, "from_us": self.from_us, "to_us": unix_us()}),
        );
        ms
    }
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(work).await.unwrap()
}

/// The legacy Explorer sequence: list 50, recognize 16 at a time until none
/// remain (useWorkspaceSources), Show More by cursor, Refresh as a fresh list.
async fn legacy_sequence(
    registry: Arc<SelectedWorkspaceRegistry>,
    root: String,
    first: WorkspaceEntryPage,
    steps: &mut Vec<Value>,
) -> serde_json::Map<String, Value> {
    let mut record = serde_json::Map::new();
    record.insert("rows".into(), first.items.len().into());
    let step = Step::start("recognize");
    let (registry, root, recognized) = blocking(move || {
        let mut recognized = 0;
        loop {
            let batch = registry
                .recognize(&root, first.generation, Some(16))
                .unwrap();
            recognized += batch.items.len();
            if batch.remaining == 0 || batch.items.is_empty() {
                break (registry, root, recognized);
            }
        }
    })
    .await;
    record.insert("recognize_ms".into(), step.end(steps).into());
    record.insert("recognized_rows".into(), recognized.into());
    let mut cursor = first.next_cursor.clone();
    let mut pages = Vec::new();
    for _ in 0..PAGES {
        let Some(current) = cursor.take() else { break };
        let step = Step::start("page");
        let (r, id) = (registry.clone(), root.clone());
        let page = blocking(move || r.list(&id, None, Some(&current), Some(ROWS)).unwrap()).await;
        pages.push(step.end(steps));
        cursor = page.next_cursor;
    }
    record.insert("page_ms".into(), json!(pages));
    let step = Step::start("refresh");
    let (r, id) = (registry.clone(), root.clone());
    let page = blocking(move || r.list(&id, None, None, Some(ROWS)).unwrap()).await;
    record.insert("refresh_done_ms".into(), step.end(steps).into());
    record.insert("refresh_rows".into(), page.items.len().into());
    record
}

/// The Storage Browser sequence on an installed engine, from the observe
/// gesture: first window, recognition of that window, settle, Show More ×12
/// and an explicit Refresh until its new Pass finished.
async fn observe_sequence(
    client: &Client,
    started: Instant,
    expected_rows: usize,
    scan_target: Option<u64>,
    steps: &mut Vec<Value>,
) -> serde_json::Map<String, Value> {
    let mut record = serde_json::Map::new();
    let observe = Step::start("first_window");
    let view = client.observe_root(ROWS as u32);
    client.browser.start();
    client
        .wait(&view, LIMIT, |f| f.entries.len() >= expected_rows)
        .await
        .expect("first window");
    observe.end(steps);
    record.insert("first_ms".into(), milliseconds(started).into());
    record.insert(
        "rows".into(),
        client.feed(&view, |f| f.entries.len()).into(),
    );
    // Recognition of the first window and the bounded first Pass run
    // concurrently; time each from the first window, as the user sees them.
    let step = Step::start("recognize");
    let window_at = Instant::now();
    // Bounded: an S3 forward Pass may stay open at its checkpoint.
    let limit = window_at + Duration::from_secs(15);
    let (mut recognized_ms, mut scanned_ms) = (None, None);
    let mut settled = true;
    loop {
        if recognized_ms.is_none() && client.feed(&view, |f| f.recognized()) {
            recognized_ms = Some(milliseconds(window_at));
        }
        if scanned_ms.is_none() {
            let (_, running) = client.pass(&view);
            let observed = client
                .core_coverage(&view)
                .map_or(0, |c| c.observed_entries);
            let busy = client.stats().is_some_and(|s| s.running > 0);
            if scan_target.map_or(!running && !busy, |t| observed >= t && !running && !busy) {
                scanned_ms = Some(milliseconds(window_at));
            }
        }
        if recognized_ms.is_some() && scanned_ms.is_some() {
            break;
        }
        if Instant::now() >= limit {
            settled = false;
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    step.end(steps);
    record.insert("recognize_ms".into(), json!(recognized_ms));
    record.insert("scan_after_first_window_ms".into(), json!(scanned_ms));
    let step = Step::start("settle");
    record.insert("settled".into(), settled.into());
    record.insert("settle_ms".into(), milliseconds(started).into());
    step.end(steps);
    // Let a final Status reach the sink before comparing it with the core.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let core = client.core_coverage(&view);
    record.insert(
        "observed_entries".into(),
        json!(core.as_ref().map(|c| c.observed_entries)),
    );
    record.insert("core_traversal".into(), json!(core.map(|c| c.traversal)));
    record.insert(
        "delivered_observed_entries".into(),
        json!(client.feed(&view, |f| {
            f.status.as_ref().map(|s| s.coverage.observed_entries)
        })),
    );
    record.insert(
        "delivered_traversal".into(),
        json!(client.feed(&view, |f| {
            f.status.as_ref().map(|s| s.coverage.traversal.clone())
        })),
    );
    let mut pages = Vec::new();
    for _ in 0..PAGES {
        let before = client.feed(&view, |f| f.first_name().map(str::to_owned));
        let step = Step::start("page");
        if !client.next(&view) {
            break;
        }
        let moved = client
            .wait(&view, LIMIT, |f| {
                f.first_name().map(str::to_owned) != before && !f.entries.is_empty()
            })
            .await;
        if moved.is_none() {
            break;
        }
        pages.push(step.end(steps));
    }
    record.insert("page_ms".into(), json!(pages));
    let (pass, _) = client.pass(&view);
    let step = Step::start("refresh");
    client.refresh(&view, ROWS as u32);
    // A refresh that starts no new Pass within 10 s is recorded with the
    // status the Explorer would show, not treated as a measurement failure.
    let limit = Instant::now() + Duration::from_secs(10);
    let mut refreshed = true;
    loop {
        let (now, running) = client.pass(&view);
        if now.is_some() && now != pass && !running {
            break;
        }
        if Instant::now() >= limit {
            refreshed = false;
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let refresh_ms = step.end(steps);
    record.insert("refresh_started_new_pass".into(), refreshed.into());
    if refreshed {
        record.insert("refresh_done_ms".into(), refresh_ms.into());
    }
    record.insert(
        "after_refresh".into(),
        client.feed(&view, |f| {
            json!(
                f.status
                    .as_ref()
                    .map(|s| json!({"freshness": s.freshness.state,
                "traversal": s.coverage.traversal, "progress": s.coverage.progress}))
            )
        }),
    );
    record.insert(
        "events".into(),
        client.feed(&view, |f| {
            json!({"events": f.events, "content": f.content,
            "bytes": f.event_bytes})
        }),
    );
    #[cfg(feature = "storage-browser-measurements")]
    record.insert(
        "paid_peak_bytes".into(),
        client
            .browser
            .runtime
            .scheduler
            .peak_reserved_bytes()
            .into(),
    );
    record
}

fn install_local_recognizer(browser: &ApplicationBrowser) {
    let mut state = browser.state.lock().unwrap();
    let handle = state.local_handle.clone().expect("installed Local Root");
    state.recognizer = Some(
        crate::workspace_browser::application::recognition::Recognizer::Local(
            MagicFormats.bind_shared_root(handle).unwrap(),
        ),
    );
}

fn install_s3_recognizer(browser: &ApplicationBrowser) {
    browser.state.lock().unwrap().recognizer =
        Some(crate::workspace_browser::application::recognition::Recognizer::S3(s3_recognition()));
}

pub(super) async fn local_child() -> Value {
    let mode = env("PRISENA_WPP_MODE");
    let parent = PathBuf::from(env("PRISENA_WPP_PATH"));
    let entries: usize = env("PRISENA_WPP_N").parse().unwrap();
    let path = parent.join("items");
    let instruments = begin();
    let started = Instant::now();
    let mut steps = Vec::new();
    let mut record = if mode == "legacy" {
        let step = Step::start("first_window");
        let registry = Arc::new(SelectedWorkspaceRegistry::default());
        let r = registry.clone();
        let (root, first) = blocking(move || {
            let root = r.bind_local(path, &MagicFormats).unwrap();
            let first = r.list(&root.root_id, None, None, Some(ROWS)).unwrap();
            (root, first)
        })
        .await;
        step.end(&mut steps);
        let first_ms = milliseconds(started);
        let mut record = legacy_sequence(registry, root.root_id, first, &mut steps).await;
        record.insert("first_ms".into(), first_ms.into());
        record
    } else {
        let browser_service = service();
        let client = Client::new(browser_service.clone());
        browser_service
            .select_root(&client.document, "root-test")
            .unwrap();
        browser_service
            .install_local(
                &client.document,
                "root-test",
                path,
                browser_service.preparation_version(),
            )
            .await
            .unwrap();
        install_local_recognizer(&browser_service);
        let target = entries.min(baseline::LOCAL_SCANNED_PER_DIRECTORY) as u64;
        let record = observe_sequence(
            &client,
            started,
            entries.min(ROWS),
            Some(target),
            &mut steps,
        )
        .await;
        browser_service.close();
        record
    };
    finish(instruments, &mut record);
    record.insert("source".into(), "local".into());
    record.insert("mode".into(), mode.into());
    record.insert("entries".into(), entries.into());
    record.insert("steps".into(), json!(steps));
    Value::Object(record)
}

pub(super) async fn s3_child() -> Value {
    let mode = env("PRISENA_WPP_MODE");
    let endpoint = env("PRISENA_WPP_ENDPOINT");
    let keys: usize = env("PRISENA_WPP_N").parse().unwrap();
    // Settings, Connection and AccessLease setup precede measurement.
    let (_settings, _authority, lease, facts) = access(&endpoint).await;
    let instruments = begin();
    let started = Instant::now();
    let mut steps = Vec::new();
    let mut record = if mode == "legacy" {
        let step = Step::start("first_window");
        let registry = Arc::new(SelectedWorkspaceRegistry::default());
        let r = registry.clone();
        let (root, first) = blocking(move || {
            let client = Arc::new(
                crate::remote_discovery::S3DiscoveryClient::from_access_lease(lease).unwrap(),
            );
            let root = r
                .bind_remote(
                    facts,
                    "WPP".into(),
                    "s3://bucket/".into(),
                    client,
                    s3_recognition(),
                )
                .unwrap();
            let first = r.list(&root.root_id, None, None, Some(ROWS)).unwrap();
            (root, first)
        })
        .await;
        step.end(&mut steps);
        let first_ms = milliseconds(started);
        let mut record = legacy_sequence(registry, root.root_id, first, &mut steps).await;
        record.insert("first_ms".into(), first_ms.into());
        record
    } else {
        let browser_service = service();
        let client = Client::new(browser_service.clone());
        browser_service
            .select_root(&client.document, "root-test")
            .unwrap();
        browser_service
            .install_s3(
                &client.document,
                "root-test",
                lease,
                browser_service.preparation_version(),
            )
            .unwrap();
        install_s3_recognizer(&browser_service);
        let record =
            observe_sequence(&client, started, (keys + 1).min(ROWS), None, &mut steps).await;
        browser_service.close();
        record
    };
    finish(instruments, &mut record);
    record.insert("source".into(), "s3".into());
    record.insert("mode".into(), mode.into());
    record.insert("entries".into(), keys.into());
    record.insert("steps".into(), json!(steps));
    Value::Object(record)
}

/// Expand: list the parent, then disclose its N-entry directory row.
pub(super) async fn expand_local_child() -> Value {
    let mode = env("PRISENA_WPP_MODE");
    let parent = PathBuf::from(env("PRISENA_WPP_PATH"));
    let entries: usize = env("PRISENA_WPP_N").parse().unwrap();
    let instruments = begin();
    let mut steps = Vec::new();
    let mut record = serde_json::Map::new();
    if mode == "legacy" {
        let registry = Arc::new(SelectedWorkspaceRegistry::default());
        let r = registry.clone();
        let (root, first) = blocking(move || {
            let root = r.bind_local(parent, &MagicFormats).unwrap();
            let first = r.list(&root.root_id, None, None, Some(ROWS)).unwrap();
            (root, first)
        })
        .await;
        let items = first
            .items
            .iter()
            .find(|e| e.name == "items")
            .unwrap()
            .entry_id
            .clone();
        let step = Step::start("expand");
        let page = blocking(move || {
            registry
                .list(&root.root_id, Some(&items), None, Some(ROWS))
                .unwrap()
        })
        .await;
        record.insert("expand_ms".into(), step.end(&mut steps).into());
        record.insert("rows".into(), page.items.len().into());
    } else {
        let browser_service = service();
        let client = Client::new(browser_service.clone());
        browser_service
            .select_root(&client.document, "root-test")
            .unwrap();
        browser_service
            .install_local(
                &client.document,
                "root-test",
                parent,
                browser_service.preparation_version(),
            )
            .await
            .unwrap();
        install_local_recognizer(&browser_service);
        let view = client.observe_root(ROWS as u32);
        browser_service.start();
        let named = |f: &super::client::Feed| {
            f.entries
                .iter()
                .find(|e| e.name.display == "items" && e.directory_binding_epoch.is_some())
                .cloned()
        };
        client
            .wait(&view, LIMIT, |f| named(f).is_some())
            .await
            .expect("parent window");
        if std::env::var_os("PRISENA_WPP_EXPAND_AFTER_TRACKED").is_some() {
            client
                .wait(&view, LIMIT, |f| {
                    f.status.as_ref().is_some_and(|s| {
                        s.freshness.state == BrowserFreshnessState::Observed
                            && s.navigation.qualification.reason.is_none()
                    })
                })
                .await
                .expect("tracked parent");
        }
        let entry = client.feed(&view, named).unwrap();
        let step = Step::start("expand");
        let child = client.expand(&view, &entry, ROWS as u32);
        if client
            .wait(&child, LIMIT, |f| f.entries.len() >= entries.min(ROWS))
            .await
            .is_none()
        {
            let status = client.feed(&child, |f| {
                (
                    f.events,
                    f.entries.len(),
                    serde_json::to_string(&f.status).unwrap(),
                )
            });
            panic!("expanded window: {status:?}");
        }
        record.insert("expand_ms".into(), step.end(&mut steps).into());
        record.insert(
            "rows".into(),
            client.feed(&child, |f| f.entries.len()).into(),
        );
        browser_service.close();
    }
    finish(instruments, &mut record);
    record.insert("source".into(), "local".into());
    record.insert("mode".into(), mode.into());
    record.insert("entries".into(), entries.into());
    record.insert("steps".into(), json!(steps));
    Value::Object(record)
}

pub(super) async fn expand_s3_child() -> Value {
    let mode = env("PRISENA_WPP_MODE");
    let endpoint = env("PRISENA_WPP_ENDPOINT");
    let keys: usize = env("PRISENA_WPP_N").parse().unwrap();
    let (_settings, _authority, lease, facts) = access(&endpoint).await;
    let instruments = begin();
    let mut steps = Vec::new();
    let mut record = serde_json::Map::new();
    if mode == "legacy" {
        let registry = Arc::new(SelectedWorkspaceRegistry::default());
        let r = registry.clone();
        let (root, first) = blocking(move || {
            let client = Arc::new(
                crate::remote_discovery::S3DiscoveryClient::from_access_lease(lease).unwrap(),
            );
            let root = r
                .bind_remote(
                    facts,
                    "WPP".into(),
                    "s3://bucket/".into(),
                    client,
                    s3_recognition(),
                )
                .unwrap();
            let first = r.list(&root.root_id, None, None, Some(ROWS)).unwrap();
            (root, first)
        })
        .await;
        let position = first
            .items
            .iter()
            .position(|e| e.structural_kind == WorkspaceStructuralKind::Directory)
            .unwrap();
        record.insert("directory_row_position".into(), position.into());
        let directory = first.items[position].entry_id.clone();
        let step = Step::start("expand");
        let page = blocking(move || {
            registry
                .list(&root.root_id, Some(&directory), None, Some(ROWS))
                .unwrap()
        })
        .await;
        record.insert("expand_ms".into(), step.end(&mut steps).into());
        record.insert("rows".into(), page.items.len().into());
    } else {
        let browser_service = service();
        let client = Client::new(browser_service.clone());
        browser_service
            .select_root(&client.document, "root-test")
            .unwrap();
        browser_service
            .install_s3(
                &client.document,
                "root-test",
                lease,
                browser_service.preparation_version(),
            )
            .unwrap();
        install_s3_recognizer(&browser_service);
        // A compatible endpoint keeps XML order: Contents, then CommonPrefixes,
        // per 500-entry page, so `dir/` is row 500 rather than row 0. Observe
        // the maximum window to reach it, and record where it was displayed.
        let view = client.observe_root(500);
        browser_service.start();
        let named = |f: &super::client::Feed| {
            f.entries
                .iter()
                .find(|e| e.directory_binding_epoch.is_some())
                .cloned()
        };
        client
            .wait(&view, LIMIT, |f| named(f).is_some())
            .await
            .expect("parent window");
        let entry = client.feed(&view, named).unwrap();
        record.insert(
            "directory_row_position".into(),
            client
                .feed(&view, |f| {
                    f.entries
                        .iter()
                        .position(|e| e.display_id == entry.display_id)
                })
                .into(),
        );
        let step = Step::start("expand");
        let child = client.expand(&view, &entry, ROWS as u32);
        client
            .wait(&child, LIMIT, |f| f.entries.len() >= keys.min(ROWS))
            .await
            .expect("expanded window");
        record.insert("expand_ms".into(), step.end(&mut steps).into());
        record.insert(
            "rows".into(),
            client.feed(&child, |f| f.entries.len()).into(),
        );
        browser_service.close();
    }
    finish(instruments, &mut record);
    record.insert("source".into(), "s3".into());
    record.insert("mode".into(), mode.into());
    record.insert("entries".into(), keys.into());
    record.insert("steps".into(), json!(steps));
    Value::Object(record)
}

fn modes(run: usize) -> [&'static str; 2] {
    // Alternate the order so neither mode always runs on a warmer system.
    if run.is_multiple_of(2) {
        ["legacy", "new"]
    } else {
        ["new", "legacy"]
    }
}

const METRICS: &[&str] = &[
    "/first_ms",
    "/recognize_ms",
    "/settle_ms",
    "/refresh_done_ms",
    "/expand_ms",
    "/peaks/lifetime_max_footprint_bytes",
    "/peaks/max_rss_bytes",
    "/heap/peak_bytes",
    "/process/cpu_ms",
    "/paid_peak_bytes",
    "/requests/first_window",
    "/requests/settle",
    "/requests/page",
    "/requests/refresh",
    "/requests/expand",
    "/requests/total",
];

/// Page timings are flattened so each Show More step is one sample.
fn with_page_samples(records: &mut [Value]) {
    for record in records {
        let pages: Vec<f64> = record["page_ms"]
            .as_array()
            .map(|p| p.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default();
        if !pages.is_empty() {
            record["page_median_ms"] = stats(&pages)["median"].clone();
            record["page_max_ms"] = stats(&pages)["max"].clone();
        }
    }
}

fn print_summary(name: &str, records: &[Value]) {
    let mut metrics = METRICS.to_vec();
    metrics.extend(["/page_median_ms", "/page_max_ms"]);
    for summary in summarize(records, &["source", "kind", "entries", "mode"], &metrics) {
        println!("WPP_SUMMARY {name} {summary}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "WP-P measurement: real directories up to 1M entries; isolated children"]
async fn wpp_compare_local() {
    let sizes = env_list("PRISENA_WPP_SIZES", &[1_000, 100_000, 1_000_000]);
    let runs = env_usize("PRISENA_WPP_RUNS", 5);
    let fixtures: Vec<(usize, PathBuf)> = sizes.iter().map(|&n| (n, local_fixture(n))).collect();
    let load_before = machine_load();
    let mut records = Vec::new();
    for run in 0..runs {
        for (entries, parent) in &fixtures {
            for kind in ["compare-local", "expand-local"] {
                for mode in modes(run) {
                    let mut record = child(
                        kind,
                        vec![
                            ("PRISENA_WPP_MODE", mode.into()),
                            ("PRISENA_WPP_PATH", parent.display().to_string()),
                            ("PRISENA_WPP_N", entries.to_string()),
                        ],
                    )
                    .await;
                    record["kind"] = kind.into();
                    record["run"] = run.into();
                    println!("WPP_RECORD {record}");
                    records.push(record);
                }
            }
        }
    }
    with_page_samples(&mut records);
    let load_after = machine_load();
    let mut all = vec![
        json!({"meta": {"test": "wpp_compare_local", "profile": profile(),
        "heap_feature": heap_feature(), "runs": runs, "load_before": load_before,
        "load_after": load_after}}),
    ];
    all.extend(records.iter().cloned());
    write_raw("compare-local", &all);
    print_summary("compare-local", &records);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "WP-P measurement: loopback S3 up to 1M keys; isolated children"]
async fn wpp_compare_s3() {
    let sizes = env_list("PRISENA_WPP_SIZES", &[1_000, 100_000, 1_000_000]);
    let runs = env_usize("PRISENA_WPP_RUNS", 5);
    let load_before = machine_load();
    let mut records = Vec::new();
    for &keys in &sizes {
        let bucket = FakeBucket::new(keys).await;
        for run in 0..runs {
            for kind in ["compare-s3", "expand-s3"] {
                for mode in modes(run) {
                    let before = bucket.requests().len();
                    let mut record = child(
                        kind,
                        vec![
                            ("PRISENA_WPP_MODE", mode.into()),
                            ("PRISENA_WPP_ENDPOINT", bucket.endpoint.clone()),
                            ("PRISENA_WPP_N", keys.to_string()),
                        ],
                    )
                    .await;
                    let mut requests = serde_json::Map::new();
                    for step in record["steps"].as_array().cloned().unwrap_or_default() {
                        let name = step["step"].as_str().unwrap().to_owned();
                        let count = bucket
                            .between(
                                step["from_us"].as_u64().unwrap(),
                                step["to_us"].as_u64().unwrap(),
                            )
                            .len() as u64;
                        let entry = requests.entry(name).or_insert(json!(0));
                        *entry = json!(entry.as_u64().unwrap() + count);
                    }
                    let all = &bucket.requests()[before..];
                    requests.insert("total".into(), all.len().into());
                    requests.insert(
                        "max_keys".into(),
                        json!(
                            all.iter()
                                .map(|r| r.max_keys)
                                .collect::<std::collections::BTreeSet<_>>()
                        ),
                    );
                    requests.insert(
                        "returned_entries".into(),
                        all.iter().map(|r| r.returned).sum::<usize>().into(),
                    );
                    requests.insert(
                        "body_bytes".into(),
                        all.iter().map(|r| r.body_bytes).sum::<usize>().into(),
                    );
                    requests.insert(
                        "continuation_token".into(),
                        all.iter().filter(|r| r.continuation).count().into(),
                    );
                    requests.insert(
                        "start_after".into(),
                        all.iter().filter(|r| r.start_after).count().into(),
                    );
                    requests.insert(
                        "child_prefix".into(),
                        all.iter().filter(|r| r.prefix == "dir/").count().into(),
                    );
                    record["requests"] = Value::Object(requests);
                    record["kind"] = kind.into();
                    record["run"] = run.into();
                    println!("WPP_RECORD {record}");
                    records.push(record);
                }
            }
        }
    }
    with_page_samples(&mut records);
    let load_after = machine_load();
    let mut all = vec![
        json!({"meta": {"test": "wpp_compare_s3", "profile": profile(),
        "heap_feature": heap_feature(), "runs": runs, "load_before": load_before,
        "load_after": load_after}}),
    ];
    all.extend(records.iter().cloned());
    write_raw("compare-s3", &all);
    print_summary("compare-s3", &records);
}
