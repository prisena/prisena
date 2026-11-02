//! Same loopback response with/without passive rules: actual HTTP count and
//! credential acquisition must agree. This is not AWS or native UI acceptance.
use super::*;
use prisena_format_plugin_contract::{RecognitionMarkerKindV1, RecognitionMarkerV1, SourceMode};
use prisena_format_plugin_host::DirectoryLayoutRule;

async fn comparison(with_rules: bool, objects: usize) -> (usize, u64, u128, u128) {
    let mut items = (0..objects)
        .map(|n| object(&format!("tables/file-{n:05}.parquet")))
        .collect::<String>();
    items.push_str("<CommonPrefixes><Prefix>tables/_delta_log/</Prefix></CommonPrefixes>");
    let server = Server::new(
        0,
        vec![Reply {
            body: Some(page(&items, None).into_bytes()),
            ..Reply::default()
        }],
    )
    .await;
    let mut core = Core::with_requests(&server, BrowserLeaseAcquisition::FreshPerOperation, 100);
    let view = core.observe(BrowserInterest::ForegroundDirect);
    let markers = [RecognitionMarkerV1 {
        path: "_delta_log".into(),
        kind: RecognitionMarkerKindV1::Directory,
    }];
    if with_rules {
        core.browser.test_set_layout_rules(
            [1; 32],
            &[DirectoryLayoutRule {
                format_id: "delta",
                source_modes: &[SourceMode::LocalFd],
                markers: &markers,
            }],
        );
    }
    let started = Instant::now();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            core.turn();
            if core.statuses.contains_key(&view.lease.0)
                && !core
                    .browser
                    .view(&directory().owner, &view)
                    .unwrap()
                    .0
                    .rows
                    .is_empty()
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
    let elapsed = started.elapsed().as_nanos();
    core.idle().await;
    let hint = &core.statuses[&view.lease.0].layout_hint;
    if with_rules {
        let hint = hint.as_ref().unwrap();
        assert_eq!(hint.formats()[0].format_id, "delta");
        assert_eq!(
            hint.formats()[0].callability,
            BrowserQualificationState::Unsupported
        );
    } else {
        assert!(hint.is_none());
    }
    #[cfg(feature = "storage-browser-measurements")]
    let publish_total_ns = {
        // Reuse the actual paid lease/window. Time the existing native publish
        // seam, not a second serialization or matching implementation.
        let started = Instant::now();
        for _ in 0..50 {
            core.browser
                .test_publish_view(&directory().owner, &view, false)
                .unwrap();
        }
        started.elapsed().as_nanos()
    };
    #[cfg(not(feature = "storage-browser-measurements"))]
    let publish_total_ns = 0;
    (
        server.count(),
        core.gates.acquired.load(Ordering::Acquire),
        elapsed,
        publish_total_ns,
    )
}

#[tokio::test]
async fn passive_layout_real_s3_listing_adds_no_http_request_or_acquisition() {
    let absent = comparison(false, 49).await;
    let present = comparison(true, 49).await;
    assert_eq!((absent.0, absent.1), (1, 1));
    assert_eq!((present.0, present.1), (absent.0, absent.1));
}

#[tokio::test]
async fn passive_layout_real_s3_prefix_does_not_normalize_case_escapes_or_extra_delimiters() {
    for items in [
        "<CommonPrefixes><Prefix>tables/_DELTA_LOG/</Prefix></CommonPrefixes>".to_owned(),
        "<CommonPrefixes><Prefix>tables/_delta_log%252F/</Prefix></CommonPrefixes>".to_owned(),
        "<CommonPrefixes><Prefix>tables/_delta_log//</Prefix></CommonPrefixes>".to_owned(),
        object("tables/_delta_log"),
    ] {
        let server = Server::new(
            0,
            vec![Reply {
                body: Some(page(&items, None).into_bytes()),
                ..Reply::default()
            }],
        )
        .await;
        let mut core =
            Core::with_requests(&server, BrowserLeaseAcquisition::FreshPerOperation, 100);
        let view = core.observe(BrowserInterest::ForegroundDirect);
        let markers = [RecognitionMarkerV1 {
            path: "_delta_log".into(),
            kind: RecognitionMarkerKindV1::Directory,
        }];
        core.browser.test_set_layout_rules(
            [1; 32],
            &[DirectoryLayoutRule {
                format_id: "delta",
                source_modes: &[SourceMode::LocalFd],
                markers: &markers,
            }],
        );
        core.idle().await;
        assert!(
            core.statuses[&view.lease.0].layout_hint.is_none(),
            "{items}"
        );
        assert_eq!(server.count(), 1);
        assert_eq!(core.gates.acquired.load(Ordering::Acquire), 1);
    }
}

#[cfg(feature = "storage-browser-measurements")]
#[tokio::test]
#[ignore = "paired WP14 first-window timing; run explicitly on a quiet host"]
async fn passive_layout_first_window_measurement() {
    let mut baseline = Vec::new();
    let mut hints = Vec::new();
    let mut baseline_publish = Vec::new();
    let mut hints_publish = Vec::new();
    // Preserve execution order and original totals. Serialize only after all
    // timed samples, so report allocation is outside the paired loop.
    let mut samples = Vec::with_capacity(40);
    for i in 0..20 {
        for enabled in [i % 2 == 0, i % 2 != 0] {
            let (requests, acquisitions, ns, publish_total_ns) = comparison(enabled, 499).await;
            assert_eq!((requests, acquisitions), (1, 1));
            samples.push((i, enabled, requests, acquisitions, ns, publish_total_ns));
            let publish_ns = publish_total_ns / 50;
            if enabled {
                hints.push(ns);
                hints_publish.push(publish_ns);
            } else {
                baseline.push(ns);
                baseline_publish.push(publish_ns);
            }
        }
    }
    baseline.sort_unstable();
    hints.sort_unstable();
    baseline_publish.sort_unstable();
    hints_publish.sort_unstable();
    println!(
        "WP14_LAYOUT_FIRST_WINDOW {}",
        serde_json::json!({
            "samplesPerMode":20, "rowsPerResponse":500, "windowRows":50,
            "httpRequests":1, "acquisitions":1,
            "firstWindowPollingSleepMs":1, "medianConvention":"upper order statistic at index 10",
            "sampleColumns":["pair","hintsEnabled","httpRequests","acquisitions","firstWindowNs","publishTotalNs"],
            "samplesInExecutionOrder":samples,
            "withoutHintsMedianNs":baseline[10], "withHintsMedianNs":hints[10],
            "withoutHintsMaxNs":baseline[19], "withHintsMaxNs":hints[19],
            "publishCallsPerSample":50,
            "withoutHintsPublishMedianNs":baseline_publish[10], "withHintsPublishMedianNs":hints_publish[10],
            "withoutHintsPublishMaxNs":baseline_publish[19], "withHintsPublishMaxNs":hints_publish[19]
        })
    );
}
