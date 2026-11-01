//! Real FSEvents → the application core's published, applied update, quiet
//! and under sustained write load from a separate writer process. Each probe
//! times one uniquely named create from the write call to the sink having
//! applied an event containing it (before Channel/WebView; no per-write
//! flush). Small directories read the delivered window; the 4k-entry cohort
//! reads the core's resident projection, since a new name can fall outside
//! the first window.
use super::client::Client;
use super::usage::Usage;
use super::*;
use std::time::Instant;

const PROBE_LIMIT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
struct Scenario {
    name: &'static str,
    base: usize,
    load: &'static str,
    rate: u64,
    probes: usize,
    resident: bool,
}

const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "quiet-40",
        base: 40,
        load: "none",
        rate: 0,
        probes: 60,
        resident: false,
    },
    Scenario {
        name: "modify-40-200ops",
        base: 40,
        load: "modify",
        rate: 200,
        probes: 60,
        resident: false,
    },
    Scenario {
        name: "subtree-40-1000ops",
        base: 40,
        load: "subtree",
        rate: 1000,
        probes: 60,
        resident: false,
    },
    Scenario {
        name: "quiet-4k",
        base: 4000,
        load: "none",
        rate: 0,
        probes: 40,
        resident: true,
    },
    Scenario {
        name: "modify-4k-200ops",
        base: 4000,
        load: "modify",
        rate: 200,
        probes: 40,
        resident: true,
    },
    // Beyond the 10,000-entry Local scan ceiling: a new name in hash order
    // may lie past every bounded scan/probe, in either path.
    Scenario {
        name: "quiet-20k",
        base: 20_000,
        load: "none",
        rate: 0,
        probes: 10,
        resident: true,
    },
];

/// The separate writer process: `modify` rewrites 20 files in the observed
/// directory with changing sizes; `subtree` alternately creates and deletes
/// files in its unobserved `busy/` child. Paced to `rate` operations/second.
/// It stops at the parent's stop file, and on its own when the parent test
/// process is gone (reparented) or after `PRISENA_WPP_LOAD_MAX_SECONDS`
/// (default 900 s), so an aborted run cannot keep loading fseventsd.
pub(super) async fn load_child() -> Value {
    let directory = PathBuf::from(std::env::var("PRISENA_WPP_LOAD_DIR").unwrap());
    let kind = std::env::var("PRISENA_WPP_LOAD_KIND").unwrap();
    let rate: u64 = std::env::var("PRISENA_WPP_LOAD_RATE")
        .unwrap()
        .parse()
        .unwrap();
    let longest = Duration::from_secs(
        std::env::var("PRISENA_WPP_LOAD_MAX_SECONDS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(900),
    );
    let parent = std::os::unix::process::parent_id();
    let stop = directory.with_extension("stop");
    tokio::task::spawn_blocking(move || {
        let interval = Duration::from_secs_f64(1.0 / rate as f64);
        let started = Instant::now();
        let mut ops: u64 = 0;
        loop {
            if ops.is_multiple_of(50)
                && (stop.exists()
                    || std::os::unix::process::parent_id() != parent
                    || started.elapsed() >= longest)
            {
                break;
            }
            match kind.as_str() {
                "modify" => {
                    let path = directory.join(format!("load-{:02}", ops % 20));
                    std::fs::write(path, vec![b'x'; 1 + (ops % 97) as usize]).unwrap();
                }
                _ => {
                    let path = directory
                        .join("busy")
                        .join(format!("tmp-{}", (ops / 2) % 64));
                    if ops.is_multiple_of(2) {
                        std::fs::write(path, b"x").unwrap();
                    } else {
                        let _ = std::fs::remove_file(path);
                    }
                }
            }
            ops += 1;
            let due = interval.mul_f64(ops as f64);
            if let Some(wait) = due.checked_sub(started.elapsed()) {
                std::thread::sleep(wait);
            }
        }
        let seconds = started.elapsed().as_secs_f64();
        json!({"load_ops": ops, "load_seconds": seconds, "load_rate": ops as f64 / seconds})
    })
    .await
    .unwrap()
}

fn resident(client: &Client, view: &BrowserViewRef, name: &str) -> bool {
    let view = &client.current(view);
    let state = client.browser.state.lock().unwrap();
    let Some(Engine::Local(browser)) = state.engine.as_ref() else {
        return false;
    };
    browser
        .view(&client.document.0, view)
        .is_ok_and(|(projection, _, _)| projection.rows.iter().any(|r| r.wire.name.display == name))
}

fn watching(client: &Client) -> bool {
    let state = client.browser.state.lock().unwrap();
    matches!(state.engine.as_ref(), Some(Engine::Local(b))
        if b.driver().driver.sync().is_some_and(|s| s.watching()))
}

async fn scenario(scenario: Scenario, run: usize) -> Value {
    let directory = checks_dir().join(format!(
        "fsevents-{}-{run}-{}",
        scenario.name,
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    for n in 0..scenario.base {
        std::fs::write(directory.join(format!("base-{n:05}")), b"base").unwrap();
    }
    if scenario.load == "modify" {
        for n in 0..20 {
            std::fs::write(directory.join(format!("load-{n:02}")), b"x").unwrap();
        }
    }
    if scenario.load == "subtree" {
        std::fs::create_dir(directory.join("busy")).unwrap();
    }
    let directory = directory.canonicalize().unwrap();
    let browser = service();
    let client = Client::new(browser.clone());
    browser.select_root(&client.document, "root-test").unwrap();
    browser
        .install_local(
            &client.document,
            "root-test",
            directory.clone(),
            browser.preparation_version(),
        )
        .await
        .unwrap();
    let rows = if scenario.resident { 50 } else { 200 };
    let view = client.observe_root(rows);
    browser.start();
    let tracked = client
        .wait(&view, Duration::from_secs(30), |f| {
            f.status.as_ref().is_some_and(|s| {
                s.freshness.state == BrowserFreshnessState::Observed
                    && s.navigation.qualification.reason.is_none()
            })
        })
        .await;
    // A directory beyond the scan ceiling may stay coverage-limited; it still
    // needs a real stream for its probes to mean anything.
    assert!(
        (tracked.is_some() || scenario.base > baseline::LOCAL_SCANNED_PER_DIRECTORY)
            && watching(&client),
        "real FSEvents tracking"
    );
    let writer = (scenario.load != "none").then(|| {
        let stop = directory.with_extension("stop");
        let _ = std::fs::remove_file(&stop);
        let executable = std::env::current_exe().unwrap();
        let child = std::process::Command::new(executable)
            .args(["--exact", CHILD_TEST, "--ignored", "--nocapture"])
            .env("PRISENA_WPP_CHILD", "load")
            .env("PRISENA_WPP_LOAD_DIR", &directory)
            .env("PRISENA_WPP_LOAD_KIND", scenario.load)
            .env("PRISENA_WPP_LOAD_RATE", scenario.rate.to_string())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        (child, stop)
    });
    tokio::time::sleep(Duration::from_secs(2)).await;
    let events_before = client.feed(&view, |f| f.events);
    let before = Usage::now();
    let started = Instant::now();
    let mut latencies = Vec::new();
    let mut misses = 0;
    for probe in 0..scenario.probes {
        let name = format!("probe-{probe:03}");
        let path = directory.join(&name);
        let begun = Instant::now();
        std::fs::write(&path, b"probe").unwrap();
        let mut seen = None;
        while begun.elapsed() < PROBE_LIMIT {
            let visible = if scenario.resident {
                resident(&client, &view, &name)
            } else {
                client.feed(&view, |f| f.entries.iter().any(|e| e.name.display == name))
            };
            if visible {
                seen = Some(begun.elapsed().as_secs_f64() * 1000.0);
                break;
            }
            // Reading the resident projection takes the core's state lock and
            // walks every row: poll it at 10 ms so the observer does not starve
            // the pump (a 0.5 ms poll of 4,000 rows hid most probes).
            tokio::time::sleep(if scenario.resident {
                Duration::from_millis(10)
            } else {
                Duration::from_micros(500)
            })
            .await;
        }
        match seen {
            Some(ms) => latencies.push(ms),
            None => misses += 1,
        }
        // Spread probes over the FSEvents latency period (10–59 ms gaps).
        tokio::time::sleep(Duration::from_millis(10 + (probe as u64 * 37) % 50)).await;
    }
    let seconds = started.elapsed().as_secs_f64();
    let after = Usage::now();
    let events = client.feed(&view, |f| f.events) - events_before;
    let load = writer.map(|(child, stop)| {
        std::fs::write(&stop, b"").unwrap();
        let output = child.wait_with_output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        stdout
            .lines()
            .find_map(|line| line.strip_prefix(RESULT_PREFIX))
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .unwrap_or(Value::Null)
    });
    let still_watching = watching(&client);
    browser.close();
    let _ = std::fs::remove_dir_all(&directory);
    let _ = std::fs::remove_file(directory.with_extension("stop"));
    json!({"scenario": scenario.name, "run": run, "base_entries": scenario.base,
        "load": scenario.load, "target_rate": scenario.rate, "writer": load,
        "probes": scenario.probes, "misses": misses, "latency_ms": stats(&latencies),
        "samples_ms": latencies, "events_during_probes": events,
        "process_during_probes": after.since(&before, seconds),
        "watching_after": still_watching, "tracked": tracked.is_some(),
        "detection": if scenario.resident {"resident"} else {"window"}})
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "WP-P measurement: real fseventsd, separate writer process; run outside the sandbox"]
async fn wpp_fsevents_latency() {
    let runs = env_usize("PRISENA_WPP_RUNS", 3);
    let only = std::env::var("PRISENA_WPP_SCENARIOS").ok();
    let load_before = machine_load();
    let mut records = Vec::new();
    for run in 0..runs {
        for scenario in SCENARIOS {
            if only
                .as_deref()
                .is_some_and(|o| !o.split(',').any(|n| n == scenario.name))
            {
                continue;
            }
            let record = self::scenario(*scenario, run).await;
            println!("WPP_RECORD {record}");
            records.push(record);
        }
    }
    let load_after = machine_load();
    for name in SCENARIOS.iter().map(|s| s.name) {
        let samples: Vec<f64> = records
            .iter()
            .filter(|r| r["scenario"] == name)
            .flat_map(|r| r["samples_ms"].as_array().cloned().unwrap_or_default())
            .filter_map(|v| v.as_f64())
            .collect();
        let misses: u64 = records
            .iter()
            .filter(|r| r["scenario"] == name)
            .map(|r| r["misses"].as_u64().unwrap())
            .sum();
        if !samples.is_empty() {
            println!(
                "WPP_SUMMARY fsevents {name} pooled={} misses={misses}",
                stats(&samples)
            );
        }
    }
    let mut all = vec![
        json!({"meta": {"test": "wpp_fsevents_latency", "profile": profile(),
        "heap_feature": heap_feature(), "runs": runs, "load_before": load_before,
        "load_after": load_after}}),
    ];
    all.extend(records.iter().cloned());
    write_raw("fsevents", &all);
}

/// Diagnosis for the large-directory misses: one probe per directory size,
/// printing the core's projection and Pass state while it waits.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "WP-P diagnosis: real fseventsd; prints core state per 100 ms"]
async fn wpp_fsevents_probe_diagnosis() {
    let burst = std::env::var("PRISENA_WPP_DIAG_BURST")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(1);
    for base in [40usize, 400, 2000, 4000] {
        let directory = checks_dir().join(format!("fsevents-diag-{base}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        for n in 0..base {
            std::fs::write(directory.join(format!("base-{n:05}")), b"base").unwrap();
        }
        let directory = directory.canonicalize().unwrap();
        let browser = service();
        let client = Client::new(browser.clone());
        browser.select_root(&client.document, "root-test").unwrap();
        browser
            .install_local(
                &client.document,
                "root-test",
                directory.clone(),
                browser.preparation_version(),
            )
            .await
            .unwrap();
        let view = client.observe_root(50);
        browser.start();
        let tracked = client
            .wait(&view, Duration::from_secs(30), |f| {
                f.status.as_ref().is_some_and(|s| {
                    s.freshness.state == BrowserFreshnessState::Observed
                        && s.navigation.qualification.reason.is_none()
                })
            })
            .await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        let state_line = |client: &Client| {
            let current = client.current(&view);
            let state = client.browser.state.lock().unwrap();
            let Some(Engine::Local(b)) = state.engine.as_ref() else {
                return String::new();
            };
            let (projection, reconcile, _) = b.view(&client.document.0, &current).unwrap();
            format!(
                "rows={} probe={} dirty={} pass={} enumeration={:?} observed={} traversal={:?} progress={:?} running={}",
                projection.rows.len(),
                projection
                    .rows
                    .iter()
                    .any(|r| r.wire.name.display == "probe-x"),
                reconcile.dirty_count(),
                reconcile.pass.is_some(),
                reconcile.enumeration,
                reconcile.coverage.observed_entries,
                reconcile.coverage.traversal,
                reconcile.coverage.progress,
                b.stats().running,
            )
        };
        println!(
            "WPP_DIAG base={base} tracked={tracked:?} before: {}",
            state_line(&client)
        );
        let begun = Instant::now();
        // A burst of earlier creations, 50 ms apart, before the timed probe.
        for n in 0..burst.saturating_sub(1) {
            std::fs::write(directory.join(format!("burst-{n:03}")), b"burst").unwrap();
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        std::fs::write(directory.join("probe-x"), b"probe").unwrap();
        let mut seen = None;
        for tick in 0..60 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let line = state_line(&client);
            if tick % 5 == 0 || line.contains("probe=true") {
                println!(
                    "WPP_DIAG base={base} t={}ms {line}",
                    begun.elapsed().as_millis()
                );
            }
            if line.contains("probe=true") {
                seen = Some(begun.elapsed().as_millis());
                break;
            }
        }
        println!(
            "WPP_DIAG base={base} seen={seen:?} status={:?}",
            client.feed(&view, |f| f
                .status
                .as_ref()
                .map(|s| (s.freshness.state.clone(), s.coverage.traversal.clone())))
        );
        browser.close();
        let _ = std::fs::remove_dir_all(&directory);
    }
}

/// Diagnosis: the latency scenario's probe sequence on a 4,000-entry
/// directory, printing the core state whenever a probe is not seen in 3 s.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "WP-P diagnosis: real fseventsd; sequential probes in a 4k directory"]
async fn wpp_fsevents_sequence_diagnosis() {
    let base = 4000;
    let directory = checks_dir().join(format!("fsevents-seq-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    for n in 0..base {
        std::fs::write(directory.join(format!("base-{n:05}")), b"base").unwrap();
    }
    let directory = directory.canonicalize().unwrap();
    let browser = service();
    let client = Client::new(browser.clone());
    browser.select_root(&client.document, "root-test").unwrap();
    browser
        .install_local(
            &client.document,
            "root-test",
            directory.clone(),
            browser.preparation_version(),
        )
        .await
        .unwrap();
    let view = client.observe_root(50);
    browser.start();
    client
        .wait(&view, Duration::from_secs(30), |f| {
            f.status.as_ref().is_some_and(|s| {
                s.freshness.state == BrowserFreshnessState::Observed
                    && s.navigation.qualification.reason.is_none()
            })
        })
        .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let state_line = |client: &Client| {
        let current = client.current(&view);
        let state = client.browser.state.lock().unwrap();
        let Some(Engine::Local(b)) = state.engine.as_ref() else {
            return String::new();
        };
        let (projection, reconcile, watermark) = b.view(&client.document.0, &current).unwrap();
        format!(
            "wm={watermark:?} events={} rows={} dirty={} pass={} observed={} traversal={:?} progress={:?} running={} pause={:?}",
            client.feed(&view, |f| f.events),
            projection.rows.len(),
            reconcile.dirty_count(),
            reconcile.pass.is_some(),
            reconcile.coverage.observed_entries,
            reconcile.coverage.traversal,
            reconcile.coverage.progress,
            b.stats().running,
            client.feed(&view, |f| f
                .status
                .as_ref()
                .map(|s| s.freshness.state.clone())),
        )
    };
    for probe in 0..12 {
        let name = format!("probe-{probe:03}");
        let begun = Instant::now();
        std::fs::write(directory.join(&name), b"probe").unwrap();
        let mut seen = None;
        while begun.elapsed() < Duration::from_secs(3) {
            if resident(&client, &view, &name) {
                seen = Some(begun.elapsed().as_millis());
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        println!(
            "WPP_SEQ probe={probe} seen={seen:?} {}",
            state_line(&client)
        );
        tokio::time::sleep(Duration::from_millis(10 + (probe as u64 * 37) % 50)).await;
    }
    browser.close();
    let _ = std::fs::remove_dir_all(&directory);
}
