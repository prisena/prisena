//! Each invocation measures one directory in an isolated Core process.
use std::time::Instant;

use crate::wp7_measurement_allocator as heap;

use super::*;

fn terminal(status: &BrowserViewStatus) -> bool {
    !matches!(
        status.coverage.traversal,
        BrowserTraversal::NotStarted | BrowserTraversal::InProgress
    )
}

fn item(index: usize) -> String {
    format!("item-{index:07}")
}

fn milliseconds(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "run with spikes/hdfs-app-acceptance/directory_scale.py"]
async fn stock_hdfs_directory_scale() {
    let Ok(port) = std::env::var("PRISENA_HDFS_SCALE_PORT") else {
        return;
    };
    let size: usize = std::env::var("PRISENA_HDFS_SCALE_ENTRIES")
        .unwrap()
        .parse()
        .unwrap();
    assert!([10_000, 100_000, 1_000_000].contains(&size));
    let mut mounted = mount(
        port.parse().unwrap(),
        "stock-directory-scale",
        "reader",
        MinimumProtectionV2::FollowCluster,
    );
    mounted.path = HdfsAbsolutePath::new(&format!("/size-{size}")).unwrap();
    let baseline_heap = heap::start();
    let started = Instant::now();
    let mut fixture = BrowserFixture::open(mounted).await;
    let mut observation = fixture.observe(json!({ "kind": "root" }));
    let window_rows = baseline::UI_DEFAULT_ROWS as usize;
    let mut status = fixture
        .receive_window(&mut observation, |status, rows| {
            rows.len() == window_rows || terminal(status)
        })
        .await;
    let first_result_ms = milliseconds(started);
    let first_window_ms = if observation.entries.is_empty() {
        assert!(
            matches!(
                &status.freshness.state,
                BrowserFreshnessState::Paused { issue } if issue.code == BrowserErrorCode::Protocol
            ),
            "{status:?}"
        );
        None
    } else {
        assert_eq!(observation.entries.len(), window_rows, "{status:?}");
        Some(first_result_ms)
    };
    let mut reached = 0;
    let mut advance_ms = Vec::new();
    while !observation.entries.is_empty() {
        for entry in &observation.entries {
            assert_eq!(entry.name.display, item(reached));
            reached += 1;
        }
        assert!(reached <= 5_000);
        if status.navigation.next.is_none() && !terminal(&status) {
            status = fixture
                .receive_until(&mut observation, |status| {
                    status.navigation.next.is_some() || terminal(status)
                })
                .await;
        }
        let Some(cursor) = status.navigation.next else {
            break;
        };
        let expected = item(reached);
        let turn = Instant::now();
        assert!(matches!(
            fixture.command(
                BrowserCommandKind::Advance,
                json!({ "view": observation.view, "intent": { "kind": "next", "cursor": cursor } }),
                None
            ),
            BrowserReceiptOutcome::Advanced { .. }
        ));
        status = fixture
            .receive_window(&mut observation, |status, rows| {
                (rows.len() == window_rows || terminal(status))
                    && rows.first().is_some_and(|row| row.name.display == expected)
            })
            .await;
        advance_ms.push(milliseconds(turn));
    }
    assert!(terminal(&status));
    assert_eq!(status.coverage.observed_entries as usize, reached);
    let peak = heap::peak();
    let resident = {
        let state = fixture.browser.state.lock().unwrap();
        let Some(Engine::Hdfs(browser)) = &state.engine else {
            panic!("expected HDFS Browser engine");
        };
        browser.stats().resident
    };
    let paid_peak = fixture.browser.runtime.scheduler.peak_reserved_bytes();
    let pause = match status.freshness.state {
        BrowserFreshnessState::Paused { issue } => Some(issue.code),
        _ => None,
    };
    fixture.release(observation);
    fixture.browser.close();
    println!(
        "HDFS_DIRECTORY_SCALE {}",
        json!({
            "entries": size,
            "window_rows": window_rows,
            "first_result_ms": first_result_ms,
            "first_window_ms": first_window_ms,
            "advance_ms": advance_ms,
            "reached": reached,
            "traversal": status.coverage.traversal,
            "pause": pause,
            "resident_rows": resident,
            "heap_baseline_bytes": baseline_heap,
            "heap_peak_bytes": peak,
            "paid_peak_bytes": paid_peak,
        })
    );
}
