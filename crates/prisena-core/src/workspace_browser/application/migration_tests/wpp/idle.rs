//! Idle cost after the first display: whole-process CPU, context switches and
//! wakeups over a quiet interval, plus Local calls (feature) and loopback S3
//! requests made only by background calibration. One isolated child each.
use super::client::Client;
use super::s3_fake::FakeBucket;
use super::usage::Usage;
use super::*;
use std::time::Instant;

const ROWS: usize = baseline::UI_DEFAULT_ROWS;
const LIMIT: Duration = Duration::from_secs(90);

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name}"))
}

fn watching(browser: &ApplicationBrowser) -> Option<bool> {
    let state = browser.state.lock().unwrap();
    match state.engine.as_ref()? {
        Engine::Local(local) => local.driver().driver.sync().map(|s| s.watching()),
        _ => None,
    }
}

/// Wait for the first window, recognition and the end of all running work;
/// a Local Root additionally waits for real FSEvents tracking (Observed with
/// no polling reason after the post-start re-baseline).
async fn settle(client: &Client, view: &BrowserViewRef, rows: usize, local: bool) -> Value {
    client
        .wait(view, LIMIT, |f| f.entries.len() >= rows)
        .await
        .expect("first window");
    client
        .wait(view, Duration::from_secs(10), |f| f.recognized())
        .await;
    // A directory beyond the scan ceiling may never report Observed; record
    // what it shows instead of requiring it (real FSEvents is checked apart).
    let tracked = if local {
        client
            .wait(view, Duration::from_secs(30), |f| {
                f.status.as_ref().is_some_and(|s| {
                    s.freshness.state == BrowserFreshnessState::Observed
                        && s.navigation.qualification.reason.is_none()
                })
            })
            .await
            .is_some()
    } else {
        false
    };
    let limit = Instant::now() + LIMIT;
    let mut settled = true;
    while client.stats().is_some_and(|s| s.running > 0) {
        if Instant::now() >= limit {
            settled = false;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    tokio::time::sleep(Duration::from_secs(3)).await;
    json!({"tracked": tracked, "settled": settled,
        "status": client.feed(view, |f| f.status.as_ref().map(|s| json!({
            "freshness": s.freshness.state, "traversal": s.coverage.traversal,
            "progress": s.coverage.progress, "reason": s.navigation.qualification.reason})))})
}

/// The legacy Explorer's first display: one 50-row page, then recognition.
fn legacy_first_display(registry: &SelectedWorkspaceRegistry, root: &str) {
    let page = registry.list(root, None, None, Some(ROWS)).unwrap();
    loop {
        let batch = registry.recognize(root, page.generation, Some(16)).unwrap();
        if batch.remaining == 0 || batch.items.is_empty() {
            break;
        }
    }
}

pub(super) async fn idle_child() -> Value {
    let source = env("PRISENA_WPP_IDLE_SOURCE");
    let mode = std::env::var("PRISENA_WPP_MODE").unwrap_or_default();
    let seconds = env_usize("PRISENA_WPP_IDLE_SECONDS", 60) as u64;
    let entries = env_usize("PRISENA_WPP_N", 0);
    let mut keep: Vec<Box<dyn std::any::Any>> = Vec::new();
    let mut browser_handle = None;
    let mut settle_record = Value::Null;
    let recognize = std::env::var_os("PRISENA_WPP_NO_RECOGNIZER").is_none();
    match (source.as_str(), mode.as_str()) {
        ("baseline", _) => {}
        ("local", "legacy") | ("s3", "legacy") => {
            let registry = Arc::new(SelectedWorkspaceRegistry::default());
            let r = registry.clone();
            if source == "local" {
                let path = PathBuf::from(env("PRISENA_WPP_PATH")).join("items");
                tokio::task::spawn_blocking(move || {
                    let root = r.bind_local(path, &MagicFormats).unwrap();
                    legacy_first_display(&r, &root.root_id);
                })
                .await
                .unwrap();
            } else {
                let (settings, authority, lease, facts) =
                    access(&env("PRISENA_WPP_ENDPOINT")).await;
                tokio::task::spawn_blocking(move || {
                    let client = Arc::new(
                        crate::remote_discovery::S3DiscoveryClient::from_access_lease(lease)
                            .unwrap(),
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
                    legacy_first_display(&r, &root.root_id);
                })
                .await
                .unwrap();
                keep.push(Box::new((settings, authority)));
            }
            keep.push(Box::new(registry));
        }
        ("local", "new") => {
            let path = PathBuf::from(env("PRISENA_WPP_PATH")).join("items");
            let browser = service();
            let client = Client::new(browser.clone());
            browser.select_root(&client.document, "root-test").unwrap();
            browser
                .install_local(
                    &client.document,
                    "root-test",
                    path,
                    browser.preparation_version(),
                )
                .await
                .unwrap();
            if recognize {
                let mut state = browser.state.lock().unwrap();
                let handle = state.local_handle.clone().unwrap();
                state.recognizer = Some(
                    crate::workspace_browser::application::recognition::Recognizer::Local(
                        MagicFormats.bind_shared_root(handle).unwrap(),
                    ),
                );
            }
            let view = client.observe_root(ROWS as u32);
            browser.start();
            settle_record = settle(&client, &view, entries.min(ROWS), true).await;
            browser_handle = Some(browser);
            keep.push(Box::new(client));
        }
        ("s3", "new") => {
            let (settings, authority, lease, _) = access(&env("PRISENA_WPP_ENDPOINT")).await;
            let browser = service();
            let client = Client::new(browser.clone());
            browser.select_root(&client.document, "root-test").unwrap();
            browser
                .install_s3(
                    &client.document,
                    "root-test",
                    lease,
                    browser.preparation_version(),
                )
                .unwrap();
            browser.state.lock().unwrap().recognizer = Some(
                crate::workspace_browser::application::recognition::Recognizer::S3(s3_recognition()),
            );
            let view = client.observe_root(ROWS as u32);
            browser.start();
            settle_record = settle(&client, &view, (entries + 1).min(ROWS), false).await;
            browser_handle = Some(browser);
            keep.push(Box::new(client));
            keep.push(Box::new((settings, authority)));
        }
        other => panic!("unknown idle cohort {other:?}"),
    }
    let watching_before = browser_handle.as_deref().and_then(watching);
    #[cfg(feature = "storage-browser-measurements")]
    prisena_format_plugin_host::storage_browser_measurements::start();
    let before = Usage::now();
    let from_us = unix_us();
    let started = Instant::now();
    tokio::time::sleep(Duration::from_secs(seconds)).await;
    let elapsed = started.elapsed().as_secs_f64();
    let after = Usage::now();
    let to_us = unix_us();
    let mut record = serde_json::Map::new();
    #[cfg(feature = "storage-browser-measurements")]
    {
        let calls = prisena_format_plugin_host::storage_browser_measurements::finish();
        record.insert(
            "idle_local_calls".into(),
            json!({"directory_opens": calls.directory_opens, "read_calls": calls.read_calls,
                "entries": calls.entries, "stat_calls": calls.stat_calls}),
        );
    }
    record.insert("idle".into(), after.since(&before, elapsed));
    record.insert("peaks".into(), after.peaks());
    record.insert("from_us".into(), from_us.into());
    record.insert("to_us".into(), to_us.into());
    record.insert("watching_before".into(), json!(watching_before));
    record.insert(
        "watching_after".into(),
        json!(browser_handle.as_deref().and_then(watching)),
    );
    record.insert("source".into(), source.into());
    record.insert("mode".into(), mode.into());
    record.insert("entries".into(), entries.into());
    record.insert("settle".into(), settle_record);
    record.insert("recognizer".into(), recognize.into());
    if let Some(browser) = browser_handle {
        browser.close();
    }
    drop(keep);
    Value::Object(record)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "WP-P measurement: idle CPU/wakeups over quiet intervals; isolated children"]
async fn wpp_idle() {
    let seconds = env_usize("PRISENA_WPP_IDLE_SECONDS", 60);
    let local_sizes = env_list("PRISENA_WPP_SIZES", &[1_000, 1_000_000]);
    let s3_keys = env_usize("PRISENA_WPP_S3_KEYS", 100_000);
    let load_before = machine_load();
    let mut records = Vec::new();
    let common = |source: &str, mode: &str, entries: usize| {
        vec![
            ("PRISENA_WPP_IDLE_SOURCE", source.to_owned()),
            ("PRISENA_WPP_MODE", mode.to_owned()),
            ("PRISENA_WPP_N", entries.to_string()),
            ("PRISENA_WPP_IDLE_SECONDS", seconds.to_string()),
        ]
    };
    let mut run = |record: Value| {
        println!("WPP_RECORD {record}");
        records.push(record);
    };
    run(child("idle", common("baseline", "", 0)).await);
    for &entries in &local_sizes {
        let parent = local_fixture(entries);
        for mode in ["legacy", "new"] {
            let mut envs = common("local", mode, entries);
            envs.push(("PRISENA_WPP_PATH", parent.display().to_string()));
            run(child("idle", envs).await);
        }
    }
    let bucket = FakeBucket::new(s3_keys).await;
    for mode in ["legacy", "new"] {
        let mut envs = common("s3", mode, s3_keys);
        envs.push(("PRISENA_WPP_ENDPOINT", bucket.endpoint.clone()));
        let mut record = child("idle", envs).await;
        let idle = bucket.between(
            record["from_us"].as_u64().unwrap(),
            record["to_us"].as_u64().unwrap(),
        );
        record["idle_requests"] = idle.len().into();
        record["idle_returned_entries"] = idle.iter().map(|r| r.returned).sum::<usize>().into();
        run(record);
    }
    let load_after = machine_load();
    let mut all = vec![json!({"meta": {"test": "wpp_idle", "profile": profile(),
        "heap_feature": heap_feature(), "seconds": seconds, "load_before": load_before,
        "load_after": load_after}})];
    all.extend(records.iter().cloned());
    write_raw("idle", &all);
}
