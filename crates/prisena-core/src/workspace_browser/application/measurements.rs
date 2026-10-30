//! Isolated process measurements. The S3 fixture remains in the parent so its
//! response allocations do not pollute either client's measured heap.
use super::*;
use crate::wp7_measurement_allocator as heap;
use prisena_format_plugin_host::storage_browser_measurements as io;
use serde_json::{Value, json};

fn io_json(s: io::Snapshot) -> Value {
    json!({"directory_opens":s.directory_opens,"read_calls":s.read_calls,"entries":s.entries,
        "stat_calls":s.stat_calls,"volume_queries":s.volume_queries,"type_queries":s.type_queries})
}

pub(super) async fn comparison() {
    let directory = fixture();
    for n in 0..10_000 {
        std::fs::write(
            directory.path().join(format!("file-{n:06}.parquet")),
            b"PAR1PAR1",
        )
        .unwrap();
    }
    for keys in [0, 500, 5000] {
        let server = if keys > 0 {
            Some(FakeS3::new(keys, false).await)
        } else {
            None
        };
        let mut results = Vec::new();
        for mode in ["legacy", "new"] {
            let executable = std::env::current_exe().unwrap();
            let path = directory.path().canonicalize().unwrap();
            let endpoint = server
                .as_ref()
                .map(|s| s.endpoint.clone())
                .unwrap_or_default();
            let output = tokio::task::spawn_blocking(move || std::process::Command::new(executable)
                .args(["--exact", "workspace_browser::application::migration_tests::measurements::measurement_child", "--ignored", "--nocapture"])
                .env("PRISENA_WP7_MEASURE_MODE", mode).env("PRISENA_WP7_MEASURE_KEYS", keys.to_string())
                .env("PRISENA_WP7_MEASURE_PATH", path).env("PRISENA_WP7_MEASURE_ENDPOINT", endpoint)
                .output().unwrap()).await.unwrap();
            assert!(
                output.status.success(),
                "child failed: {}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let stdout = String::from_utf8(output.stdout).unwrap();
            let mut result: Value = stdout
                .lines()
                .find_map(|line| line.strip_prefix("WP7_MEASURE "))
                .map(|line| serde_json::from_str(line).unwrap())
                .expect("measurement record");
            result["http_requests"] = json!(
                server
                    .as_ref()
                    .map_or(0, |s| s.requests.swap(0, Ordering::AcqRel))
            );
            assert_eq!(result["rows"], baseline::UI_DEFAULT_ROWS);
            assert!(
                result["peak_heap_bytes"]
                    .as_u64()
                    .is_some_and(|bytes| bytes > 0)
            );
            results.push(result);
        }
        let old = &results[0];
        let new = &results[1];
        println!(
            "{}",
            json!({"source":if keys==0 {"Local"} else {"S3 loopback"}, "items":if keys==0 {10_000} else {keys},
            "legacy_first_ms":old["first_ms"], "new_first_ms":new["first_ms"], "new_browse_ms":new["browse_ms"],
            "legacy_rows":old["rows"], "new_rows":new["rows"], "new_pump":"start",
            "legacy_baseline_heap_bytes":old["baseline_heap_bytes"], "new_baseline_heap_bytes":new["baseline_heap_bytes"],
            "legacy_peak_heap_bytes":old["peak_heap_bytes"], "new_peak_heap_bytes":new["peak_heap_bytes"],
            "new_paid_reservation_peak_bytes":new["paid_reservation_peak_bytes"],
            "legacy_local_ops":old["local_ops"], "new_local_ops":new["local_ops"],
            "legacy_network_requests":old["http_requests"], "new_network_requests":new["http_requests"]})
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "private isolated measurement process; invoked by wp7_migration_comparison"]
async fn measurement_child() {
    let Ok(mode) = std::env::var("PRISENA_WP7_MEASURE_MODE") else {
        return;
    };
    let keys: usize = std::env::var("PRISENA_WP7_MEASURE_KEYS")
        .unwrap()
        .parse()
        .unwrap();
    let path = std::path::PathBuf::from(std::env::var_os("PRISENA_WP7_MEASURE_PATH").unwrap());
    let endpoint = std::env::var("PRISENA_WP7_MEASURE_ENDPOINT").unwrap();
    let remote = if keys > 0 {
        Some(access(&endpoint).await)
    } else {
        None
    };
    // Credential setup and fixture creation are outside the measured interval.
    // Both modes include cold Root/client construction and first display.
    let baseline_heap = heap::start();
    io::start();
    let started = std::time::Instant::now();
    let (rows, paid, browse_ms, browser) = if mode == "legacy" {
        let registry = Arc::new(SelectedWorkspaceRegistry::default());
        let root = if let Some((_, _, lease, facts)) = &remote {
            let client = Arc::new(
                crate::remote_discovery::S3DiscoveryClient::from_access_lease(lease.clone())
                    .unwrap(),
            );
            registry
                .bind_remote(
                    facts.clone(),
                    "WP7".into(),
                    "s3://bucket/".into(),
                    client,
                    RemoteRecognition::default(),
                )
                .unwrap()
        } else {
            registry.bind_local(path, &NoFormats).unwrap()
        };
        let before_list = std::time::Instant::now();
        let page = tokio::task::spawn_blocking(move || {
            registry.list(&root.root_id, None, None, Some(baseline::UI_DEFAULT_ROWS))
        })
        .await
        .unwrap()
        .unwrap();
        (
            page.items.len(),
            0,
            before_list.elapsed().as_secs_f64() * 1000.0,
            None,
        )
    } else {
        let browser = service();
        let doc = browser.document();
        browser.select_root(&doc, "root-test").unwrap();
        if let Some((_, _, lease, _)) = &remote {
            browser
                .install_s3(
                    &doc,
                    "root-test",
                    lease.clone(),
                    browser.preparation_version(),
                )
                .unwrap();
        } else {
            browser
                .install_local(&doc, "root-test", path, browser.preparation_version())
                .await
                .unwrap();
        }
        let window = first_window_rows_driven(
            &browser,
            &doc,
            baseline::UI_DEFAULT_ROWS,
            baseline::UI_DEFAULT_ROWS,
            true,
        )
        .await
        .unwrap();
        (
            window.rows,
            browser.runtime.scheduler.peak_reserved_bytes(),
            window.elapsed_ms,
            Some(browser),
        )
    };
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let peak_heap = heap::peak();
    let counts = io::finish();
    if let Some(browser) = browser {
        browser.close();
    }
    println!(
        "WP7_MEASURE {}",
        json!({"mode":mode,"rows":rows,"first_ms":elapsed,"browse_ms":browse_ms,
        "baseline_heap_bytes":baseline_heap,"peak_heap_bytes":peak_heap,"paid_reservation_peak_bytes":paid,"local_ops":io_json(counts)})
    );
}
