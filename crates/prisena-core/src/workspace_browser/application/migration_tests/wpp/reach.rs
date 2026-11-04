//! Large-directory reach and order, legacy versus Storage Browser: how far
//! Show More/scrolling can go, whether the end is reachable and whether the
//! displayed sequence is sorted. Plus the raw Local `getattrlistbulk`
//! traversal of every entry, the I/O floor of a complete Local listing.
use super::client::Client;
use super::s3_fake::FakeBucket;
use super::usage::Usage;
use super::*;
use std::collections::HashSet;
use std::time::Instant;

/// The largest window either path serves; reach does not depend on it.
const WINDOW: usize = 500;
const STEP_LIMIT: Duration = Duration::from_secs(30);

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name}"))
}

/// Display-order bookkeeping over successive windows/pages.
#[derive(Default)]
struct Order {
    seen: HashSet<String>,
    windows: usize,
    sorted_within: bool,
    sorted_across: bool,
    last: Option<String>,
    first_unsorted: Option<(String, String)>,
    directory_positions: Vec<usize>,
}

impl Order {
    fn new() -> Self {
        Self {
            sorted_within: true,
            sorted_across: true,
            ..Self::default()
        }
    }
    fn window(&mut self, names: &[(String, bool)]) {
        self.windows += 1;
        for pair in names.windows(2) {
            if pair[0].0.as_bytes() > pair[1].0.as_bytes() {
                self.sorted_within = false;
                self.first_unsorted
                    .get_or_insert((pair[0].0.clone(), pair[1].0.clone()));
            }
        }
        if let (Some(last), Some((first, _))) = (&self.last, names.first())
            && last.as_bytes() > first.as_bytes()
        {
            self.sorted_across = false;
            self.first_unsorted
                .get_or_insert((last.clone(), first.clone()));
        }
        for (name, directory) in names {
            if self.seen.insert(name.clone()) && *directory {
                self.directory_positions.push(self.seen.len() - 1);
            }
        }
        self.last = names.last().map(|(n, _)| n.clone());
    }
    fn json(&self) -> Value {
        json!({"reached": self.seen.len(), "windows": self.windows,
            "sorted_within_windows": self.sorted_within, "sorted_across_windows": self.sorted_across,
            "first_unsorted_pair": self.first_unsorted, "directory_positions": self.directory_positions})
    }
}

/// Legacy: Show More by cursor, 500 per page, until no cursor remains.
async fn legacy(registry: Arc<SelectedWorkspaceRegistry>, root: String) -> Value {
    tokio::task::spawn_blocking(move || {
        let started = Instant::now();
        let mut order = Order::new();
        let mut cursor: Option<String> = None;
        let mut truncated = false;
        let mut pages = 0;
        loop {
            let page = registry
                .list(&root, None, cursor.as_deref(), Some(WINDOW))
                .unwrap();
            pages += 1;
            truncated |= page.truncated;
            let names: Vec<(String, bool)> = page
                .items
                .iter()
                .map(|e| {
                    (
                        e.name.clone(),
                        e.structural_kind == WorkspaceStructuralKind::Directory,
                    )
                })
                .collect();
            order.window(&names);
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        json!({"order": order.json(), "truncated": truncated, "requests_or_pages": pages,
            "end_reached": !truncated, "elapsed_ms": started.elapsed().as_secs_f64() * 1000.0})
    })
    .await
    .unwrap()
}

fn resident(client: &Client, view: &BrowserViewRef) -> (usize, usize) {
    let current = client.current(view);
    let state = client.browser.state.lock().unwrap();
    let engine = state.engine.as_ref().unwrap();
    with_engine!(engine, browser, {
        let projection = browser.view(&client.document.0, &current).unwrap().0;
        (projection.rows.len(), projection.bytes())
    })
}

/// Storage Browser: Advance until no Next is offered and no work runs.
/// Optional cadence/advance limits belong only to this ignored consumer. They
/// never change BrowserPolicy, source limits, ACK timing or request admission.
async fn browser(client: &Client) -> Value {
    let started = Instant::now();
    let initial_pause_ms = env_usize("PRISENA_WPP_INITIAL_PAUSE_MS", 200);
    let page_delay_ms = env_usize("PRISENA_WPP_PAGE_DELAY_MS", 0);
    let advance_limit = env_usize("PRISENA_WPP_ADVANCE_LIMIT", 4_000);
    let view = client.observe_root(WINDOW as u32);
    client.browser.start();
    client
        .wait(&view, STEP_LIMIT, |f| !f.entries.is_empty())
        .await
        .expect("first window");
    let names = |client: &Client| {
        client.feed(&view, |f| {
            f.entries
                .iter()
                .map(|e| {
                    (
                        e.name.display.clone(),
                        e.kind == BrowserEntryKind::Directory,
                    )
                })
                .collect::<Vec<_>>()
        })
    };
    // Sample automatic collection before the first Advance. A fixed pause is
    // not a claim that the source settled; retain its actual status and work.
    tokio::time::sleep(Duration::from_millis(initial_pause_ms as u64)).await;
    let before_advance_unix_us = unix_us();
    let before_status = client.feed(&view, |f| f.status.clone()).unwrap();
    let (before_rows, before_bytes) = resident(client, &view);
    let before_advance = json!({
        "at_unix_us": before_advance_unix_us,
        "observed_entries": before_status.coverage.observed_entries,
        "traversal": before_status.coverage.traversal,
        "progress": before_status.coverage.progress,
        "mode": before_status.navigation.mode,
        "relocation": before_status.navigation.relocation,
        "next_offered": before_status.navigation.next.is_some(),
        "running": client.stats().map(|stats| stats.running),
        "resident_rows": before_rows, "resident_accounted_bytes": before_bytes,
    });
    let mut order = Order::new();
    order.window(&names(client));
    let mut advances = 0;
    let mut stalled_waits = 0;
    loop {
        if advances >= advance_limit {
            break;
        }
        if page_delay_ms != 0 {
            tokio::time::sleep(Duration::from_millis(page_delay_ms as u64)).await;
        }
        let before = client.feed(&view, |f| f.first_name().map(str::to_owned));
        if client.next(&view) {
            advances += 1;
            let moved = client
                .wait(&view, STEP_LIMIT, |f| {
                    f.first_name().map(str::to_owned) != before && !f.entries.is_empty()
                })
                .await;
            if moved.is_none() {
                break;
            }
            // A window past the resident frontier fills from a new operation.
            let limit = Instant::now() + STEP_LIMIT;
            loop {
                let (_, running) = client.pass(&view);
                let full = client.feed(&view, |f| f.entries.len() >= WINDOW);
                if full || (!running && client.stats().is_some_and(|s| s.running == 0)) {
                    break;
                }
                if Instant::now() > limit {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            order.window(&names(client));
            continue;
        }
        // No Next yet: wait for scan progress, or stop once nothing runs.
        stalled_waits += 1;
        let offered = client
            .wait(&view, Duration::from_secs(3), |f| {
                f.status
                    .as_ref()
                    .is_some_and(|s| s.navigation.next.is_some())
            })
            .await;
        if offered.is_none() && client.stats().is_some_and(|s| s.running == 0) {
            break;
        }
    }
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let status = client.feed(&view, |f| f.status.clone()).unwrap();
    let (rows, bytes) = resident(client, &view);
    json!({"order": order.json(), "advances": advances, "stalled_waits": stalled_waits,
        "consumer": {"initial_pause_ms": initial_pause_ms, "page_delay_ms": page_delay_ms,
            "advance_limit": advance_limit, "stopped_at_advance_limit": advances >= advance_limit},
        "before_advance": before_advance,
        "elapsed_ms": elapsed_ms, "traversal": status.coverage.traversal,
        "progress": status.coverage.progress, "observed_entries": status.coverage.observed_entries,
        "relocation": status.navigation.relocation, "next_offered": status.navigation.next.is_some(),
        "end_reached": advances < advance_limit
            && matches!(status.coverage.traversal, BrowserTraversal::CompletedTraversal { .. }),
        "resident_rows": rows, "resident_accounted_bytes": bytes,
        "accounted_bytes_per_resident_row": bytes as f64 / rows.max(1) as f64})
}

pub(super) async fn reach_child() -> Value {
    let source = env("PRISENA_WPP_SOURCE");
    let mode = env("PRISENA_WPP_MODE");
    let entries: usize = env("PRISENA_WPP_N").parse().unwrap();
    let remote = if source == "s3" {
        Some(access(&env("PRISENA_WPP_ENDPOINT")).await)
    } else {
        None
    };
    #[cfg(feature = "storage-browser-measurements")]
    let heap_baseline = crate::wp7_measurement_allocator::start();
    let before = Usage::now();
    let started = Instant::now();
    let mut result = if mode == "legacy" {
        let registry = Arc::new(SelectedWorkspaceRegistry::default());
        let r = registry.clone();
        let remote_lease = remote
            .as_ref()
            .map(|(_, _, lease, facts)| (lease.clone(), facts.clone()));
        let path =
            (source == "local").then(|| PathBuf::from(env("PRISENA_WPP_PATH")).join("items"));
        let root = tokio::task::spawn_blocking(move || match remote_lease {
            Some((lease, facts)) => {
                let client = Arc::new(
                    crate::remote_discovery::S3DiscoveryClient::from_access_lease(lease).unwrap(),
                );
                r.bind_remote(
                    facts,
                    "WPP".into(),
                    "s3://bucket/".into(),
                    client,
                    s3_recognition(),
                )
                .unwrap()
                .root_id
            }
            None => r.bind_local(path.unwrap(), &MagicFormats).unwrap().root_id,
        })
        .await
        .unwrap();
        legacy(registry, root).await
    } else {
        let service = service();
        let client = Client::new(service.clone());
        service.select_root(&client.document, "root-test").unwrap();
        match &remote {
            Some((_, _, lease, _)) => {
                service
                    .install_s3(
                        &client.document,
                        "root-test",
                        lease.clone(),
                        service.preparation_version(),
                    )
                    .unwrap();
            }
            None => {
                service
                    .install_local(
                        &client.document,
                        "root-test",
                        PathBuf::from(env("PRISENA_WPP_PATH")).join("items"),
                        service.preparation_version(),
                    )
                    .await
                    .unwrap();
            }
        }
        let result = browser(&client).await;
        service.close();
        result
    };
    let after = Usage::now();
    result["process"] = after.since(&before, started.elapsed().as_secs_f64());
    result["peaks"] = after.peaks();
    #[cfg(feature = "storage-browser-measurements")]
    {
        result["heap"] = json!({"baseline_bytes": heap_baseline,
            "peak_bytes": crate::wp7_measurement_allocator::peak()});
    }
    result["source"] = source.into();
    result["mode"] = mode.into();
    result["entries"] = entries.into();
    result
}

/// Every entry of the directory through the Driver's own bulk stream (fixed
/// 32 KiB buffer); nothing is retained, so this is the complete-listing I/O
/// and parse floor, not a Storage Browser traversal.
pub(super) async fn traverse_child() -> Value {
    let path = PathBuf::from(env("PRISENA_WPP_PATH")).join("items");
    #[cfg(feature = "storage-browser-measurements")]
    let heap_baseline = crate::wp7_measurement_allocator::start();
    let before = Usage::now();
    let started = Instant::now();
    let (entries, refills, bulk_bytes) = tokio::task::spawn_blocking(move || {
        let root = prisena_format_plugin_host::root_handle::RootHandle::open(&path).unwrap();
        let directory = root.open_directory(Path::new("")).unwrap();
        let mut stream = directory.stream().unwrap();
        let (mut entries, mut refills, mut bulk_bytes) = (0u64, 0u64, 0u64);
        loop {
            if !stream.buffered() {
                if stream.ended() {
                    break;
                }
                bulk_bytes += stream.refill().unwrap() as u64;
                refills += 1;
                continue;
            }
            if stream.pop().unwrap().is_some() {
                entries += 1;
            }
        }
        (entries, refills, bulk_bytes)
    })
    .await
    .unwrap();
    let seconds = started.elapsed().as_secs_f64();
    let after = Usage::now();
    #[cfg_attr(not(feature = "storage-browser-measurements"), allow(unused_mut))]
    let mut result = json!({"entries_read": entries, "bulk_calls": refills,
        "bulk_returned_bytes": bulk_bytes,
        "scope": "raw DirectoryStream; no Browser projection or raised production scan cap",
        "elapsed_ms": seconds * 1000.0, "process": after.since(&before, seconds), "peaks": after.peaks()});
    #[cfg(feature = "storage-browser-measurements")]
    {
        result["heap"] = json!({"baseline_bytes": heap_baseline,
            "peak_bytes": crate::wp7_measurement_allocator::peak()});
    }
    result
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "WP-P measurement: reach/order of 100k/1M Local and loopback S3; isolated children"]
async fn wpp_reach() {
    let sizes = env_list("PRISENA_WPP_SIZES", &[100_000, 1_000_000]);
    let selected_source = std::env::var("PRISENA_WPP_REACH_SOURCE").unwrap_or("all".into());
    let selected_mode = std::env::var("PRISENA_WPP_REACH_MODE").unwrap_or("all".into());
    assert!(matches!(selected_source.as_str(), "all" | "local" | "s3"));
    assert!(matches!(selected_mode.as_str(), "all" | "legacy" | "new"));
    let modes: Vec<_> = ["legacy", "new"]
        .into_iter()
        .filter(|mode| selected_mode == "all" || selected_mode == *mode)
        .collect();
    let load_before = machine_load();
    let mut records = Vec::new();
    for &entries in &sizes {
        if selected_source != "s3" {
            let parent = local_fixture(entries);
            for &mode in &modes {
                let mut record = child(
                    "reach",
                    vec![
                        ("PRISENA_WPP_SOURCE", "local".into()),
                        ("PRISENA_WPP_MODE", mode.into()),
                        ("PRISENA_WPP_PATH", parent.display().to_string()),
                        ("PRISENA_WPP_N", entries.to_string()),
                    ],
                )
                .await;
                record["kind"] = "reach".into();
                println!("WPP_RECORD {record}");
                records.push(record);
            }
            let mut record = child(
                "traverse",
                vec![
                    ("PRISENA_WPP_PATH", parent.display().to_string()),
                    ("PRISENA_WPP_N", entries.to_string()),
                ],
            )
            .await;
            record["kind"] = "raw-traversal".into();
            record["source"] = "local".into();
            record["entries"] = entries.into();
            println!("WPP_RECORD {record}");
            records.push(record);
        }
        if selected_source == "local" {
            continue;
        }
        let bucket = FakeBucket::new(entries).await;
        for &mode in &modes {
            let before = bucket.requests().len();
            let mut record = child(
                "reach",
                vec![
                    ("PRISENA_WPP_SOURCE", "s3".into()),
                    ("PRISENA_WPP_MODE", mode.into()),
                    ("PRISENA_WPP_ENDPOINT", bucket.endpoint.clone()),
                    ("PRISENA_WPP_N", entries.to_string()),
                ],
            )
            .await;
            let all = &bucket.requests()[before..];
            let sampled_at = record["before_advance"]["at_unix_us"].as_u64();
            let before_advance_requests = sampled_at.map(|at| {
                all.iter()
                    .filter(|request| request.at_unix_us <= at)
                    .count()
            });
            record["requests"] = json!({"total": all.len(),
                "before_first_advance_sample": before_advance_requests,
                "response_body_bytes": all.iter().map(|r| r.body_bytes).sum::<usize>(),
                "returned_entries": all.iter().map(|r| r.returned).sum::<usize>(),
                "max_keys": all.iter().map(|r| r.max_keys).collect::<std::collections::BTreeSet<_>>()});
            record["kind"] = "reach".into();
            println!("WPP_RECORD {record}");
            records.push(record);
        }
    }
    let load_after = machine_load();
    let mut all = vec![json!({"meta": {"test": "wpp_reach", "profile": profile(),
        "heap_feature": heap_feature(), "window": WINDOW,
        "selected_source": selected_source, "selected_mode": selected_mode,
        "source_kind": "Local or anonymous loopback S3-compatible; not AWS qualification",
        "load_before": load_before,
        "load_after": load_after}})];
    all.extend(records.iter().cloned());
    write_raw("reach", &all);
}
