//! Fixture creation and the other cohorts live outside the measured child.
use super::*;
use crate::wp7_measurement_allocator as heap;
use prisena_format_plugin_host::storage_browser_measurements as io;
use serde_json::{Value, json};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "creates a real million-entry directory; isolated counting-allocator children"]
async fn wp8_million_directory_memory() {
    let fixture = fixture();
    let directory = fixture.path().join("entries");
    std::fs::create_dir(&directory).unwrap();
    let mut created = 0;
    let mut records = Vec::new();
    for count in [10_000, 100_000, 1_000_000] {
        // Groups keep the per-inode hard-link count below APFS's limit. Each
        // measured directory entry is a real regular file, with unique spelling.
        while created < count {
            let source = fixture.path().join(format!("seed-{}", created / 10_000));
            if created % 10_000 == 0 {
                std::fs::write(&source, b"fixture").unwrap();
            }
            std::fs::hard_link(&source, directory.join(format!("item-{created:07}"))).unwrap();
            created += 1;
        }
        println!("WP8 fixture entries={count}; starting isolated allocator child");
        let executable = std::env::current_exe().unwrap();
        let directory = directory.canonicalize().unwrap();
        let output = tokio::task::spawn_blocking(move || {
            std::process::Command::new(executable)
                .args(["--exact", "workspace_browser::application::local_sync_tests::measurements::wp8_memory_child", "--ignored", "--nocapture"])
                .env("PRISENA_WP8_MEMORY_PATH", directory)
                .env("PRISENA_WP8_MEMORY_N", count.to_string())
                .output().unwrap()
        }).await.unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        let record: Value = stdout
            .lines()
            .find_map(|line| line.strip_prefix("WP8_MEMORY "))
            .map(|line| serde_json::from_str(line).unwrap())
            .expect("measurement record");
        println!("WP8_MEMORY {record}");
        records.push(record);
    }
    let middle = records[1]["heap_peak_bytes"].as_u64().unwrap();
    let million = records[2]["heap_peak_bytes"].as_u64().unwrap();
    // Bounded runtime/queue scheduling variation, not an N-scaled allowance.
    assert!(million <= middle + 2 * 1024 * 1024);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "private isolated child of wp8_million_directory_memory"]
async fn wp8_memory_child() {
    let Some(path) = std::env::var_os("PRISENA_WP8_MEMORY_PATH") else {
        return;
    };
    let count: usize = std::env::var("PRISENA_WP8_MEMORY_N")
        .unwrap()
        .parse()
        .unwrap();
    let baseline = heap::start();
    io::start();
    let h = Harness::new(Path::new(&path)).await;
    h.start(false);
    h.wait(|f| f.entries.len() == 50).await;
    tokio::time::timeout(Duration::from_secs(90), async {
        loop {
            let observed = {
                let state = h.browser.state.lock().unwrap();
                let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
                    panic!("local")
                };
                let feed = h.feed.lock().unwrap();
                browser
                    .view(&h.document.0, feed.view.as_ref().unwrap())
                    .unwrap()
                    .1
                    .coverage
                    .observed_entries
            };
            if observed >= baseline::LOCAL_SCANNED_PER_DIRECTORY as u64 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .expect("policy's 10k scan ceiling reached");
    let peak = heap::peak();
    let calls = io::finish();
    let state = h.browser.state.lock().unwrap();
    let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
        panic!("local")
    };
    let policy = browser.scheduler.policy();
    assert!(browser.stats().resident <= policy.projection.resident.count);
    assert!((peak - baseline) as u64 <= policy.scheduler.per_root.bytes);
    assert!(
        calls.entries < 20_000,
        "bounded actual bulk read-ahead, independent of N"
    );
    println!(
        "WP8_MEMORY {}",
        json!({
            "entries_in_directory":count,"baseline_heap_bytes":baseline,"heap_peak_bytes":peak,
            "paid_peak_bytes":browser.scheduler.peak_reserved_bytes(),"resident_rows":browser.stats().resident,
            "fd_reservations":browser.scheduler.usage().file_descriptors,"input_entries":calls.entries,
            "read_calls":calls.read_calls,"watching":browser.driver().driver.sync().unwrap().watching(),
            "heap_scope":"Rust allocator requests incl. baseline; excludes CF/libc/mappings/stacks; no Channel/UI"
        })
    );
}
