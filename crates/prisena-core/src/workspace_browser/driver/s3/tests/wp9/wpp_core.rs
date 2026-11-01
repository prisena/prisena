//! WP-P (docs/research/storage-browser-performance-20261031.md): the real
//! S3 Driver and core over loopback with the synthetic AWS-general
//! declaration (ordered, StartAfter), unlike WP9's measurement, under the
//! production Slice (4096 logical requests): forward reach, request counts,
//! order and resident bytes per row, then window-refresh scaling up to 1M
//! keys and 16 windows. Keys are seven-digit so 1M stays in byte order.
use super::*;

/// A lazy fixture: `tables/kNNNNNNN`, pages produced on request only.
fn lazy_server(keys: usize) -> Server {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url: url::Url = format!("http://{}/", listener.local_addr().unwrap())
        .parse()
        .unwrap();
    let listener = TcpListener::from_std(listener).unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    let task = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut request = Vec::new();
                let mut byte = [0];
                while !request.ends_with(b"\r\n\r\n") {
                    if socket.read(&mut byte).await.unwrap_or(0) == 0 {
                        return;
                    }
                    request.push(byte[0]);
                }
                let text = String::from_utf8(request).unwrap();
                let target = text.split_whitespace().nth(1).unwrap();
                let target: url::Url = format!("http://fixture{target}").parse().unwrap();
                seen.lock().unwrap().push((target.clone(), Instant::now()));
                let query: HashMap<_, _> = target.query_pairs().into_owned().collect();
                let start = query
                    .get("continuation-token")
                    .and_then(|v| v.strip_prefix("offset-"))
                    .and_then(|v| v.parse().ok())
                    .or_else(|| {
                        query
                            .get("start-after")
                            .and_then(|v| v.strip_prefix("tables/k"))
                            .and_then(|v| v.parse::<usize>().ok())
                            .map(|v| v + 1)
                    })
                    .unwrap_or(0);
                let count = query.get("max-keys").unwrap().parse::<usize>().unwrap();
                let end = start.saturating_add(count).min(keys);
                let token = (end < keys).then(|| format!("offset-{end}"));
                let entries = (start.min(end)..end)
                    .map(|i| object(&format!("tables/k{i:07}")))
                    .collect::<String>();
                let body = page(&entries, token.as_deref());
                let header = format!(
                    "HTTP/1.1 200 Fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(body.as_bytes()).await;
            });
        }
    });
    Server {
        url,
        replies: Arc::new(Mutex::new(VecDeque::new())),
        requests,
        task,
    }
}

async fn settle(core: &mut Core, limit: Duration) {
    tokio::time::timeout(limit, async {
        let mut idle = 0;
        loop {
            core.turn();
            if core.browser.stats().running == 0 {
                idle += 1;
            } else {
                idle = 0;
            }
            if idle >= 3 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .expect("core settles");
}

#[tokio::test]
#[ignore = "WP-P measurement: production-Slice S3 forward reach over loopback"]
async fn wpp_s3_core_forward_reach() {
    let logical = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1)))
        .unwrap()
        .slice
        .logical_requests;
    for keys in [100_000, 1_000_000] {
        let server = lazy_server(keys);
        let mut core = Core::with_requests(
            &server,
            BrowserLeaseAcquisition::MountedRootGeneration,
            logical,
        );
        let started = Instant::now();
        let view = core.observe_rows(BrowserInterest::ForegroundDirect, 500);
        settle(&mut core, Duration::from_secs(120)).await;
        let prefetch_requests = server.count();
        let prefetch_ms = started.elapsed().as_secs_f64() * 1000.0;
        let prefetch_observed = core.statuses[&view.lease.0].coverage.observed_entries;
        let mut advances = 0;
        while core.statuses[&view.lease.0].navigation.next.is_some() && advances < 4000 {
            core.next_window(&view).await;
            advances += 1;
        }
        let status = core.statuses[&view.lease.0].clone();
        let (projection, _, _) = core.browser.view(&directory().owner, &view).unwrap();
        let names: Vec<&[u8]> = projection
            .rows
            .iter()
            .map(|row| row.native.key.name.bytes())
            .collect();
        let sorted = names.windows(2).all(|pair| pair[0] < pair[1]);
        let rows = projection.rows.len();
        let bytes = projection.bytes();
        println!(
            "WPP_S3_CORE_REACH {}",
            serde_json::json!({
                "keys": keys, "declaration": "S3GeneralBucket (synthetic, ordered)",
                "logical_requests": logical, "prefetch_requests": prefetch_requests,
                "prefetch_ms": prefetch_ms, "prefetch_observed_entries": prefetch_observed,
                "advances_of_500": advances, "total_requests": server.count(),
                "elapsed_ms": started.elapsed().as_secs_f64() * 1000.0,
                "observed_entries": status.coverage.observed_entries,
                "traversal": status.coverage.traversal, "progress": status.coverage.progress,
                "relocation": status.navigation.relocation,
                "next_offered": status.navigation.next.is_some(),
                "resident_rows": rows, "resident_sorted": sorted,
                "resident_accounted_bytes": bytes,
                "accounted_bytes_per_resident_row": bytes as f64 / rows.max(1) as f64,
            })
        );
    }
}

#[tokio::test]
#[ignore = "WP-P measurement: window-refresh request scaling up to 1M keys and 16 windows"]
async fn wpp_s3_core_window_scaling() {
    for keys in [1_000, 100_000, 1_000_000] {
        for windows in [1, 2, 4, 8, 16] {
            let server = lazy_server(keys);
            let mut core = Core::mounted(&server);
            let views: Vec<_> = (0..windows)
                .map(|_| core.observe(BrowserInterest::VisibleDirectory))
                .collect();
            core.idle().await;
            let setup = server.count();
            let mut rounds = Vec::new();
            for round in 1..=12u64 {
                let before = server.count();
                let started = Instant::now();
                core.time(round * 120_000 + 1);
                core.idle().await;
                rounds.push(serde_json::json!({
                    "round": round, "requests": server.count() - before,
                    "wall_ms": started.elapsed().as_secs_f64() * 1000.0}));
                if core
                    .statuses
                    .values()
                    .all(|s| s.freshness.last_calibration.is_some())
                {
                    break;
                }
            }
            let calibrated = core
                .statuses
                .values()
                .filter(|s| s.freshness.last_calibration.is_some())
                .count();
            println!(
                "WPP_S3_CORE_SCALING {}",
                serde_json::json!({
                    "keys": keys, "windows": windows, "setup_requests": setup,
                    "rounds": rounds, "quota_rounds_to_sweep": rounds.len(),
                    "sweep_requests": server.count() - setup, "calibrated_views": calibrated,
                    "views": views.len(),
                })
            );
        }
    }
}
