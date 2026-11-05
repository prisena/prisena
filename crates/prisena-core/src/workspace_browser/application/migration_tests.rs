//! Reproducible loopback/temporary-directory measurements, not native acceptance.
use super::tests::{fixture, local, observe, outcome, service};
use super::*;
use crate::application_settings::*;
use crate::connection_registry::*;
use crate::workspace_root::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

mod ps_c;
mod resident_ring;

struct NoFormats;
impl WorkspaceFormatRecognizer for NoFormats {
    fn bind_local_root(
        &self,
        _: &std::path::Path,
    ) -> Result<Arc<dyn BoundWorkspaceFormatRecognizer>, String> {
        Ok(Arc::new(Self))
    }
}
impl BoundWorkspaceFormatRecognizer for NoFormats {
    fn recognize(&self, _: &std::path::Path) -> WorkspaceFormatRecognition {
        WorkspaceFormatRecognition::NotTarget
    }
}

#[test]
fn native_roots_in_different_windows_have_distinct_local_account_keys() {
    let directory = fixture();
    let a = SelectedWorkspaceRegistry::default();
    let b = SelectedWorkspaceRegistry::default();
    let path = directory.path().canonicalize().unwrap();
    let a = a.bind_local(path.clone(), &NoFormats).unwrap();
    let b = b.bind_local(path, &NoFormats).unwrap();
    assert_ne!(a.root_id, b.root_id);
}

struct FakeS3 {
    endpoint: String,
    requests: Arc<AtomicUsize>,
    size: Arc<AtomicUsize>,
    release: Arc<tokio::sync::Notify>,
    task: tokio::task::JoinHandle<()>,
}
impl FakeS3 {
    async fn new(keys: usize, slow: bool) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(AtomicUsize::new(0));
        let release = Arc::new(tokio::sync::Notify::new());
        let size = Arc::new(AtomicUsize::new(8));
        let response_size = size.clone();
        let count = requests.clone();
        let stop = release.clone();
        let task = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") && request.len() < 16 * 1024 {
                    let mut byte = [0];
                    if stream.read_exact(&mut byte).await.is_err() {
                        break;
                    }
                    request.push(byte[0]);
                }
                count.fetch_add(1, Ordering::AcqRel);
                if slow {
                    stop.notified().await;
                }
                let request = String::from_utf8(request).unwrap();
                let path = request.split_whitespace().nth(1).unwrap();
                let url = url::Url::parse(&format!("http://fixture{path}")).unwrap();
                let query = url
                    .query_pairs()
                    .collect::<std::collections::BTreeMap<_, _>>();
                let from = query
                    .get("continuation-token")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                let max = query
                    .get("max-keys")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(500);
                let end = (from + max).min(keys);
                let mut body = format!(
                    "<ListBucketResult><EncodingType>url</EncodingType><IsTruncated>{}</IsTruncated>",
                    end < keys
                );
                if end < keys {
                    body.push_str(&format!(
                        "<NextContinuationToken>{end}</NextContinuationToken>"
                    ));
                }
                for key in from..end {
                    body.push_str(&format!(
                        "<Contents><Key>file-{key:06}.parquet</Key><Size>{}</Size></Contents>",
                        response_size.load(Ordering::Acquire)
                    ));
                }
                body.push_str("</ListBucketResult>");
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes()).await;
            }
        });
        Self {
            endpoint,
            requests,
            size,
            release,
            task,
        }
    }
}
impl Drop for FakeS3 {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn access(
    endpoint: &str,
) -> (
    tempfile::TempDir,
    ConnectionAuthority,
    Arc<AccessLease>,
    RemoteRootFacts,
) {
    let directory = fixture();
    let SettingsStartup::FirstRun(settings) = NativeSettings::open(directory.path()).unwrap()
    else {
        panic!("fresh settings")
    };
    let mut authority = ConnectionAuthority::new(settings);
    authority
        .apply(ConnectionChangeIntent::CreateConnection {
            expected_document_revision: 0,
            display_name: "WP7 loopback".into(),
            presentation_order: 0,
            endpoint: ConnectionEndpoint::Custom {
                base_url: endpoint.into(),
                signing_region: "us-east-1".into(),
                default_bucket_region: "us-east-1".into(),
            },
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential_source: CredentialSourceIntent::Anonymous,
        })
        .unwrap();
    let connection = authority.snapshot().connections.remove(0);
    authority
        .apply(ConnectionChangeIntent::CreateMountedRoot {
            expected_document_revision: 1,
            connection_id: connection.connection_id.clone(),
            display_name: "WP7".into(),
            bucket: "bucket".into(),
            prefix: String::new(),
            region_binding: RegionBinding::ConnectionDefault,
        })
        .unwrap();
    let mount = authority.snapshot().mounted_roots.remove(0);
    let lease = Arc::new(
        authority
            .acquire(AccessIntent {
                connection_id: connection.connection_id.clone(),
                connection_revision: connection.connection_revision.clone(),
                target: RegistryDerivedTarget::MountedRoot {
                    mount_id: mount.mount_id.clone(),
                },
            })
            .await
            .unwrap(),
    );
    let facts = RemoteRootFacts {
        mount_id: mount.mount_id,
        connection_id: connection.connection_id,
        connection_name: connection.display_name,
        connection_revision: connection.connection_revision,
        transport: TransportSecurity::HttpCleartext.into(),
        file_open: crate::workspace_root::RemoteRootFileOpen::Direct,
    };
    (directory, authority, lease, facts)
}

fn collector() -> (BrowserEventSink, Arc<Mutex<Vec<BrowserEvent>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let received = events.clone();
    (
        Arc::new(move |event| {
            received.lock().unwrap().push(event);
            true
        }),
        events,
    )
}

struct FirstWindow {
    elapsed_ms: f64,
    peak: u64,
    rows: usize,
    view: BrowserViewRef,
    sequence: u64,
    navigation: BrowserNavigation,
}

async fn first_window(
    browser: &Arc<ApplicationBrowser>,
    document: &BrowserDocument,
) -> Result<(f64, u64, usize), (BrowserErrorCode, u64)> {
    first_window_rows(browser, document, baseline::UI_DEFAULT_ROWS, 1)
        .await
        .map(|window| (window.elapsed_ms, window.peak, window.rows))
}

async fn first_window_rows(
    browser: &Arc<ApplicationBrowser>,
    document: &BrowserDocument,
    rows: usize,
    minimum_rows: usize,
) -> Result<FirstWindow, (BrowserErrorCode, u64)> {
    first_window_rows_driven(browser, document, rows, minimum_rows, false).await
}

async fn first_window_rows_driven(
    browser: &Arc<ApplicationBrowser>,
    document: &BrowserDocument,
    rows: usize,
    minimum_rows: usize,
    production: bool,
) -> Result<FirstWindow, (BrowserErrorCode, u64)> {
    first_window_rows_driven_at(
        browser,
        document,
        rows,
        minimum_rows,
        production,
        BrowserDirectoryRef::Root,
    )
    .await
}

async fn first_window_rows_driven_at(
    browser: &Arc<ApplicationBrowser>,
    document: &BrowserDocument,
    rows: usize,
    minimum_rows: usize,
    production: bool,
    directory: BrowserDirectoryRef,
) -> Result<FirstWindow, (BrowserErrorCode, u64)> {
    let (sink, events) = collector();
    let started = std::time::Instant::now();
    let request_sequence = browser.state.lock().unwrap().receipts.high_water + 1;
    let mut request = observe(request_sequence);
    request["directory"] = serde_json::to_value(directory).unwrap();
    request["windowRows"] = serde_json::json!(rows);
    assert!(matches!(
        outcome(browser.command(
            document,
            BrowserCommandKind::Gesture,
            &request,
            Some(sink),
            Ok(())
        )),
        BrowserReceiptOutcome::Observed { .. }
    ));
    if production {
        browser.start();
    }
    let mut sequence = request_sequence + 1;
    let mut peak = browser.runtime.scheduler.usage().bytes;
    let deadline = started + browser.acquisition_timeout();
    let mut reset_epoch = None;
    let mut staged: Option<(
        BrowserSnapshotId,
        u32,
        u32,
        usize,
        u64,
        u64,
        BrowserNavigation,
    )> = None;
    loop {
        if !production {
            browser.pump();
        }
        peak = peak.max(browser.runtime.scheduler.usage().bytes);
        let received = std::mem::take(&mut *events.lock().unwrap());
        for event in received {
            let reset = match &event.body {
                BrowserEventBody::ResetRequired { reset } => {
                    Some((reset.reason, Some(reset.reset_id.clone())))
                }
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Aborted { .. },
                } => Some((BrowserResetReason::SnapshotAborted, None)),
                _ => None,
            };
            if let Some((reason, reset_id)) = reset
                && reset_epoch != Some(event.epoch)
            {
                reset_epoch = Some(event.epoch);
                staged = None;
                browser.command(
                    document,
                    BrowserCommandKind::Reset,
                    &serde_json::to_value(BrowserResetRequest {
                        request_sequence: sequence,
                        view: BrowserViewRef {
                            lease: event.lease.clone(),
                            epoch: event.epoch,
                        },
                        last_applied_sequence: event.sequence,
                        reason,
                        reset_id,
                    })
                    .unwrap(),
                    None,
                    Ok(()),
                );
                sequence += 1;
                continue;
            }
            let visible = match &event.body {
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Complete { window },
                } => Some((window.entries.len(), window.status.navigation.clone())),
                BrowserEventBody::Patch { patch } => {
                    Some((patch.order.len(), patch.status.navigation.clone()))
                }
                BrowserEventBody::Snapshot {
                    snapshot:
                        BrowserSnapshot::Begin {
                            snapshot_id,
                            total_rows,
                            total_encoded_bytes,
                            status,
                            ..
                        },
                } => {
                    staged = Some((
                        snapshot_id.clone(),
                        *total_rows,
                        0,
                        0,
                        *total_encoded_bytes,
                        0,
                        status.navigation.clone(),
                    ));
                    None
                }
                BrowserEventBody::Snapshot {
                    snapshot:
                        BrowserSnapshot::Chunk {
                            snapshot_id,
                            ordinal,
                            entries,
                        },
                } => {
                    let (id, _, next, count, _, bytes, _) =
                        staged.as_mut().expect("Begin precedes Chunk");
                    assert_eq!(id, snapshot_id);
                    assert_eq!(*next, *ordinal);
                    *next += 1;
                    *count += entries.len();
                    *bytes += serde_json::to_vec(&event).unwrap().len() as u64;
                    None
                }
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::End { snapshot_id },
                } => {
                    let (id, total, _, count, expected_bytes, bytes, navigation) =
                        staged.take().expect("Begin precedes End");
                    assert_eq!(&id, snapshot_id);
                    assert_eq!(total as usize, count);
                    assert_eq!(bytes, expected_bytes);
                    Some((count, navigation))
                }
                _ => None,
            };
            if let Some((count, navigation)) = visible
                && count >= minimum_rows
            {
                return Ok(FirstWindow {
                    elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
                    peak,
                    rows: count,
                    view: BrowserViewRef {
                        lease: event.lease,
                        epoch: event.epoch,
                    },
                    sequence: event.sequence,
                    navigation,
                });
            }
            if let Some(code) = paused(&event) {
                return Err((code, peak));
            }
            if matches!(
                event.body,
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Complete { .. } | BrowserSnapshot::End { .. }
                } | BrowserEventBody::Patch { .. }
            ) || matches!(&event.body, BrowserEventBody::Status { status } if status.committed_view.is_some())
            {
                browser.command(document, BrowserCommandKind::Ack, &serde_json::json!({"requestSequence":sequence,"view":{"lease":event.lease,"epoch":event.epoch},"sequence":event.sequence}), None, Ok(()));
                sequence += 1;
            }
        }
        if std::time::Instant::now() >= deadline {
            return Err((BrowserErrorCode::OperationExpired, peak));
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

#[tokio::test]
async fn native_maximum_window_preserves_segment_bytes_and_advance_gesture() {
    let directory = fixture();
    let browser = service();
    let rows = browser
        .runtime
        .scheduler
        .policy()
        .projection
        .ui_window
        .count;
    for item in 0..rows + 1 {
        std::fs::write(directory.path().join(format!("item-{item:06}")), b"test").unwrap();
    }
    let document = local(&browser, directory.path()).await;
    let first = first_window_rows(&browser, &document, rows, rows)
        .await
        .unwrap();
    assert_eq!(first.rows, rows);
    assert!(
        first.sequence > 1,
        "the maximum window uses the generated segmented protocol"
    );
    let next_sequence = || browser.state.lock().unwrap().receipts.high_water + 1;
    browser.command(&document, BrowserCommandKind::Ack, &serde_json::json!({"requestSequence":next_sequence(), "view":first.view, "sequence":first.sequence}), None, Ok(()));
    let mut passive = observe(next_sequence());
    passive["existing"] = serde_json::to_value(&first.view).unwrap();
    passive["directory"] = serde_json::json!({"kind":"existingObservation"});
    passive["windowRows"] = serde_json::json!(rows);
    assert!(matches!(
        outcome(browser.command(
            &document,
            BrowserCommandKind::Observe,
            &passive,
            Some(Arc::new(|_| true)),
            Ok(())
        )),
        BrowserReceiptOutcome::Observed { .. }
    ));
    let advance = serde_json::json!({"requestSequence":next_sequence(), "view":first.view, "intent":{"kind":"next", "cursor":first.navigation.next.unwrap()}});
    let result = browser.command(
        &document,
        BrowserCommandKind::Advance,
        &advance,
        None,
        Ok(()),
    );
    assert!(matches!(
        outcome(result.clone()),
        BrowserReceiptOutcome::Advanced { .. }
    ));
    assert_eq!(
        browser.command(
            &document,
            BrowserCommandKind::Advance,
            &advance,
            None,
            Ok(())
        ),
        result
    );
    assert_eq!(
        browser.state.lock().unwrap().subscriptions[0]
            .intent
            .interest,
        BrowserInterest::ForegroundDirect
    );
}

fn paused(event: &BrowserEvent) -> Option<BrowserErrorCode> {
    let status = match &event.body {
        BrowserEventBody::Status { status } => &status.state,
        BrowserEventBody::Snapshot {
            snapshot: BrowserSnapshot::Complete { window },
        } => &window.status,
        BrowserEventBody::Patch { patch } => &patch.status,
        _ => return None,
    };
    match &status.freshness.state {
        BrowserFreshnessState::Paused { issue } => Some(issue.code),
        _ => None,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "measurement: cargo test -p prisena-core --locked --features storage-browser-measurements wp7_migration_comparison -- --ignored --nocapture"]
async fn wp7_migration_comparison() {
    #[cfg(feature = "storage-browser-measurements")]
    measurements::comparison().await;
    #[cfg(not(feature = "storage-browser-measurements"))]
    panic!("enable --features storage-browser-measurements for isolated heap and I/O measurements");
}

#[cfg(feature = "storage-browser-measurements")]
#[path = "measurements.rs"]
mod measurements;

/// WP-P performance/parity evidence (ignored; see the module documentation).
mod wpp;

#[tokio::test]
async fn b23_b24_inflight_s3_close_and_revoke_do_not_publish_late_rows() {
    for revoke in [false, true] {
        let server = FakeS3::new(1, true).await;
        let (_settings, _authority, lease, facts) = access(&server.endpoint).await;
        let browser = service();
        let document = browser.document();
        browser.select_root(&document, "root-test").unwrap();
        browser
            .install_s3(&document, "root-test", lease, browser.preparation_version())
            .unwrap();
        let (sink, events) = collector();
        browser.command(
            &document,
            BrowserCommandKind::Gesture,
            &observe(1),
            Some(sink),
            Ok(()),
        );
        let mut acknowledged_events = 0;
        let mut request_sequence = 2;
        tokio::time::timeout(browser.acquisition_timeout(), async {
            loop {
                browser.pump();
                let received = events.lock().unwrap()[acknowledged_events..].to_vec();
                acknowledged_events += received.len();
                for event in received {
                    if matches!(event.body, BrowserEventBody::Snapshot { snapshot: BrowserSnapshot::Complete { .. } | BrowserSnapshot::End { .. } } | BrowserEventBody::Patch { .. }) {
                        browser.command(&document, BrowserCommandKind::Ack, &serde_json::json!({"requestSequence":request_sequence,"view":{"lease":event.lease,"epoch":event.epoch},"sequence":event.sequence}), None, Ok(()));
                        request_sequence += 1;
                    }
                }
                let failure = events.lock().unwrap().iter().find_map(paused);
                assert!(
                    failure.is_none(),
                    "source refused before HTTP dispatch: {failure:?}"
                );
                if server.requests.load(Ordering::Acquire) > 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .unwrap();
        let peer = ApplicationBrowser::with_runtime(browser.runtime.clone()).unwrap();
        assert!(Arc::ptr_eq(&peer.runtime, &browser.runtime));
        let directory = fixture();
        std::fs::write(directory.path().join("peer.parquet"), b"PAR1PAR1").unwrap();
        let peer_document = review_install(&peer, "root-peer", directory.path()).await;
        let closing = browser.clone();
        let revision = facts.connection_revision.clone();
        tokio::time::timeout(Duration::from_secs(2), async move {
            let close = tokio::task::spawn_blocking(move || {
                if revoke {
                    closing.revoke_revision(&revision);
                } else {
                    closing.remove_root("root-test");
                }
            });
            let controls = tokio::task::spawn_blocking(move || {
                let (sink, events) = collector();
                let BrowserReceiptOutcome::Observed { view } = outcome(peer.command(
                    &peer_document,
                    BrowserCommandKind::Gesture,
                    &review_observe(1, "root-peer"),
                    Some(sink),
                    Ok(()),
                )) else {
                    panic!("peer gesture");
                };
                peer.pump();
                let sequence = events
                    .lock()
                    .unwrap()
                    .iter()
                    .find_map(|event| {
                        matches!(
                            event.body,
                            BrowserEventBody::Snapshot {
                                snapshot: BrowserSnapshot::Complete { .. }
                            }
                        )
                        .then_some(event.sequence)
                    })
                    .unwrap();
                assert!(matches!(
                    outcome(peer.command(
                        &peer_document,
                        BrowserCommandKind::Ack,
                        &serde_json::json!({"requestSequence":2,"view":view,"sequence":sequence}),
                        None,
                        Ok(())
                    )),
                    BrowserReceiptOutcome::Acknowledged { .. }
                ));
                peer.close();
            });
            close.await.unwrap();
            controls.await.unwrap();
        })
        .await
        .expect("shared-scheduler control commands do not await S3");
        server.release.notify_one();
        for _ in 0..100 {
            browser.pump();
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert!(
            events
                .lock()
                .unwrap()
                .iter()
                .all(|event| match &event.body {
                    BrowserEventBody::Snapshot {
                        snapshot: BrowserSnapshot::Complete { window },
                    } => window.entries.is_empty(),
                    BrowserEventBody::Patch { patch } => patch.upserts.is_empty(),
                    _ => true,
                })
        );
        assert_eq!(server.requests.load(Ordering::Acquire), 1);
    }
}

#[tokio::test]
async fn b24_connection_edit_and_session_revoke_are_distinct() {
    let server = FakeS3::new(1, false).await;
    let (_settings, mut authority, lease, facts) = access(&server.endpoint).await;
    let workspace = SelectedWorkspaceRegistry::default();
    let original_root = workspace
        .bind_remote(
            facts.clone(),
            "Original".into(),
            "s3://bucket/".into(),
            Arc::new(
                crate::remote_discovery::S3DiscoveryClient::from_access_lease(lease.clone())
                    .unwrap(),
            ),
            RemoteRecognition::default(),
        )
        .unwrap();
    let browser = service();
    let document = browser.document();
    browser.select_root(&document, "root-test").unwrap();
    browser
        .install_s3(
            &document,
            "root-test",
            lease.clone(),
            browser.preparation_version(),
        )
        .unwrap();
    authority
        .apply(ConnectionChangeIntent::ReplaceConnectionAccess {
            expected_document_revision: authority.snapshot().document_revision,
            connection_id: facts.connection_id.clone(),
            expected_connection_revision: facts.connection_revision.clone(),
            endpoint: ConnectionEndpoint::Custom {
                base_url: server.endpoint.clone(),
                signing_region: "us-west-2".into(),
                default_bucket_region: "us-west-2".into(),
            },
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential: CredentialChangeIntent::KeepCurrent,
        })
        .unwrap();
    browser.configuration_changed();
    assert!(lease.authorize_request().is_ok());
    assert!(lease.admit_completion());
    assert!(!browser.needs_source(&document, "root-test", false));
    assert!(browser.needs_source(&document, "root-test", true));
    assert_eq!(server.requests.load(Ordering::Acquire), 0);
    let revision = authority
        .snapshot()
        .connections
        .remove(0)
        .connection_revision;
    let mut presentation = facts.clone();
    presentation.connection_revision = revision.clone();
    workspace
        .publish_browser_remote_presentation(
            &original_root.root_id,
            presentation.clone(),
            "Edited".into(),
            "s3://bucket/new/".into(),
        )
        .unwrap();
    assert_eq!(
        workspace.current().unwrap().unwrap().remote,
        Some(presentation.clone())
    );
    assert_eq!(
        workspace.remote_root(&original_root.root_id).unwrap(),
        Some(facts.clone())
    );
    assert!(
        workspace
            .publish_browser_remote_presentation(
                "another-root",
                presentation,
                "Wrong".into(),
                "s3://wrong/".into()
            )
            .is_err()
    );
    authority
        .revoke_previous(&facts.connection_id, &revision)
        .unwrap();
    assert!(!lease.admit_completion());
}

#[tokio::test]
async fn wp9_lazy_pool_capacity_allows_four_mounted_observations_and_retires_with_the_root() {
    let server = FakeS3::new(1, false).await;
    let (_settings, authority, lease, _) = access(&server.endpoint).await;
    let authority = Arc::new(Mutex::new(authority));
    let acquisitions = Arc::new(AtomicUsize::new(0));
    let reacquire: super::super::driver::s3::access::ReacquireLease = Arc::new({
        let acquisitions = acquisitions.clone();
        move |intent| {
            acquisitions.fetch_add(1, Ordering::AcqRel);
            let resolution = authority.lock().unwrap().begin_reacquire_session(intent);
            Box::pin(async move {
                let map = |_| failure(BrowserErrorCode::CredentialUnavailable);
                resolution.map_err(map)?.resolve().await.map_err(map)
            })
        }
    });
    let browser = service();
    let document = browser.document();
    browser.select_root(&document, "root-test").unwrap();
    browser
        .install_s3_checked(
            &document,
            "root-test",
            lease,
            browser.preparation_version(),
            None,
            Some(reacquire),
        )
        .unwrap();
    assert_eq!(
        browser.runtime.scheduler.usage().sockets,
        1,
        "reserved capacity before any client/I/O"
    );
    assert_eq!(acquisitions.load(Ordering::Acquire), 0);
    let (sink, events) = collector();
    for sequence in 1..=4 {
        assert!(matches!(
            outcome(browser.command(
                &document,
                BrowserCommandKind::Observe,
                &observe(sequence),
                Some(sink.clone()),
                Ok(())
            )),
            BrowserReceiptOutcome::Observed { .. }
        ));
    }
    let mut sequence = 5;
    let mut received = 0;
    let mut populated = std::collections::BTreeSet::new();
    tokio::time::timeout(Duration::from_secs(10), async {
        while populated.len() < 4 {
            browser.pump();
            let sent = events.lock().unwrap()[received..].to_vec();
            received += sent.len();
            for event in sent {
                assert!(paused(&event).is_none(), "{:?}", paused(&event));
                let ack = match &event.body {
                    BrowserEventBody::Snapshot { snapshot: BrowserSnapshot::Complete { window } } => {
                        if !window.entries.is_empty() { populated.insert(event.lease.0.clone()); }
                        true
                    },
                    BrowserEventBody::Patch { patch } => {
                        if !patch.upserts.is_empty() { populated.insert(event.lease.0.clone()); }
                        true
                    },
                    BrowserEventBody::Snapshot { snapshot: BrowserSnapshot::End { .. } } => true,
                    BrowserEventBody::Status { status } => status.committed_view.is_some(),
                    _ => false,
                };
                if ack {
                    browser.command(&document, BrowserCommandKind::Ack, &serde_json::json!({
                        "requestSequence":sequence,"view":{"lease":event.lease,"epoch":event.epoch},"sequence":event.sequence
                    }), None, Ok(()));
                    sequence += 1;
                }
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }).await.unwrap();
    assert_eq!(acquisitions.load(Ordering::Acquire), 0);
    assert_eq!(server.requests.load(Ordering::Acquire), 4);
    browser.remove_root("root-test");
    tokio::time::timeout(Duration::from_secs(5), async {
        while browser.runtime.scheduler.usage().sockets != 0 {
            browser.runtime.scheduler.collect_retired();
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
}

fn first_selection(
    browser: &ApplicationBrowser,
    document: &BrowserDocument,
) -> BrowserOpenSelection {
    let state = browser.state.lock().unwrap();
    let view = state.subscriptions[0].view.clone();
    let engine = state.engine.as_ref().unwrap();
    let display_id = with_engine!(
        engine,
        core,
        core.view(&document.0, &view).unwrap().0.rows[0]
            .wire
            .display_id
            .clone()
    );
    BrowserOpenSelection::CurrentNameBinding { view, display_id }
}

#[tokio::test]
async fn cr2_receipt_confirmation_precedes_s3_prepare_and_first_event() {
    let server = FakeS3::new(1, false).await;
    let (_settings, _authority, lease, _) = access(&server.endpoint).await;
    let browser = service();
    let document = browser.document();
    browser.select_root(&document, "root-test").unwrap();
    browser
        .install_s3(&document, "root-test", lease, browser.preparation_version())
        .unwrap();
    let (sink, events) = collector();
    let receipt = browser.command_deferred(
        &document,
        BrowserCommandKind::Gesture,
        &observe(1),
        Some(sink),
        Ok(()),
    );
    let BrowserReceiptOutcome::Observed { view } = outcome(receipt) else {
        panic!("receipt");
    };
    for _ in 0..20 {
        browser.pump();
        tokio::task::yield_now().await;
    }
    assert_eq!(server.requests.load(Ordering::Acquire), 0);
    assert!(events.lock().unwrap().is_empty());
    browser.confirm_receipt(&document, &view).unwrap();
    browser.confirm_receipt(&document, &view).unwrap();
    browser.pump();
    assert!(!events.lock().unwrap().is_empty());
    browser.close();
}

#[tokio::test]
async fn cr2_local_open_uses_held_descriptor_and_rejects_changed_row() {
    use std::io::Read;
    let directory = fixture();
    let path = directory.path().join("source.parquet");
    std::fs::write(&path, b"PAR1testPAR1").unwrap();
    let browser = service();
    let document = local(&browser, directory.path()).await;
    first_window(&browser, &document).await.unwrap();
    let selection = first_selection(&browser, &document);
    let source = browser.prepare_open(&document, &selection).unwrap();
    let delegated = source.delegated("source-cr2".into(), None).unwrap();
    let grant = delegated.prepare_local_grant().unwrap().unwrap();
    let mut actual = Vec::new();
    grant.descriptor().read_to_end(&mut actual).unwrap();
    assert_eq!(actual, b"PAR1testPAR1");
    // The independent accepted source survives Root release (B13).
    browser.remove_root("root-test");
    assert!(delegated.prepare_local_grant().unwrap().is_some());
    assert!(browser.accept_open(&source, || Ok(())).is_err());
    std::fs::rename(&path, directory.path().join("previous")).unwrap();
    std::fs::write(&path, b"PAR1evilPAR1").unwrap();
    assert!(delegated.prepare_local_grant().is_err());
    assert!(source.delegated("source-changed".into(), None).is_err());
}

#[tokio::test]
async fn cr2_s3_open_retains_current_binding_and_refuses_rebound_observation() {
    let server = FakeS3::new(1, false).await;
    let (_settings, mut authority, lease, _) = access(&server.endpoint).await;
    let browser = service();
    let document = browser.document();
    browser.select_root(&document, "root-test").unwrap();
    browser
        .install_s3(&document, "root-test", lease, browser.preparation_version())
        .unwrap();
    first_window(&browser, &document).await.unwrap();
    let selection = first_selection(&browser, &document);
    let source = browser.prepare_open(&document, &selection).unwrap();
    let session = Arc::new(
        authority
            .bind_session_source(source.remote_intent().unwrap())
            .unwrap(),
    );
    let delegated = source
        .delegated("source-s3-cr2".into(), Some(session.clone()))
        .unwrap();
    assert_eq!(
        delegated.connection_revision(),
        Some(session.remote_binding().connection_revision.as_str())
    );
    let wire = delegated.wire().unwrap();
    let Some(prisena_format_plugin_contract::grpc_wire::source_authority::Scope::Remote(remote)) =
        wire.scope
    else {
        panic!("remote");
    };
    assert_eq!(remote.selected_key.as_deref(), Some("file-000000.parquet"));
    browser.accept_open(&source, || Ok(())).unwrap();
    server.size.store(16, Ordering::Release);
    let next = browser.state.lock().unwrap().inner_sequence + 1;
    let mut refresh = observe(next);
    let BrowserOpenSelection::CurrentNameBinding { view, .. } = &selection else {
        unreachable!()
    };
    refresh["existing"] = serde_json::to_value(view).unwrap();
    refresh["directory"] = serde_json::json!({"kind":"existingObservation"});
    refresh["freshness"] = serde_json::json!("reconcile");
    browser.command(
        &document,
        BrowserCommandKind::Gesture,
        &refresh,
        None,
        Ok(()),
    );
    tokio::time::timeout(browser.acquisition_timeout(), async {
        loop {
            browser.pump();
            let changed = {
                let state = browser.state.lock().unwrap();
                let engine = state.engine.as_ref().unwrap();
                with_engine!(
                    engine,
                    core,
                    core.view(&document.0, view)
                        .is_ok_and(|(p, _, _)| p.rows.iter().any(|r| r.native.size == Some(16)))
                )
            };
            if changed {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
    assert!(
        browser.accept_open(&source, || Ok(())).is_err(),
        "a changed row rejects the prepared Open without a registry edit"
    );
    browser.configuration_changed();
    assert!(browser.accept_open(&source, || Ok(())).is_err());
    assert!(browser.prepare_open(&document, &selection).is_err());
    assert!(
        session.authorize_binding().is_ok(),
        "Root edits never migrate/revoke a Session"
    );
}

#[tokio::test]
async fn cr2_recognition_commits_paid_evidence_and_invalidates_rules_and_owner() {
    let directory = fixture();
    std::fs::write(directory.path().join("a.parquet"), b"PAR1PAR1").unwrap();
    let browser = service();
    let document = local(&browser, directory.path()).await;
    first_window(&browser, &document).await.unwrap();
    let selection = first_selection(&browser, &document);
    let BrowserOpenSelection::CurrentNameBinding { view, .. } = &selection else {
        unreachable!()
    };
    let before = browser.runtime.scheduler.usage().bytes;
    let mut state = browser.state.lock().unwrap();
    let engine = state.engine.as_mut().unwrap();
    with_engine!(engine, core, core.set_recognition_rules([7; 32])).unwrap();
    let work = with_engine!(engine, core, core.next_recognition(&document.0, view))
        .unwrap()
        .unwrap();
    assert!(browser.runtime.scheduler.usage().bytes > before);
    let result = BrowserRecognition::Candidates {
        candidates: vec![BrowserFormatCandidate {
            format_id: "parquet".into(),
            callability: BrowserQualificationState::Unknown,
        }],
    };
    let foreign = NativeOwner {
        window: OwnerId(document.0.window.0 + 1),
        document: document.0.document,
    };
    assert!(
        with_engine!(
            engine,
            core,
            core.commit_recognition(&foreign, &work, result.clone())
        )
        .is_err()
    );
    with_engine!(
        engine,
        core,
        core.commit_recognition(&document.0, &work, result.clone())
    )
    .unwrap();
    assert_eq!(
        with_engine!(
            engine,
            core,
            core.view(&document.0, view).unwrap().0.rows[0]
                .wire
                .recognition
                .clone()
        ),
        result
    );
    with_engine!(engine, core, core.set_recognition_rules([8; 32])).unwrap();
    assert_eq!(
        with_engine!(
            engine,
            core,
            core.view(&document.0, view).unwrap().0.rows[0]
                .wire
                .recognition
                .clone()
        ),
        BrowserRecognition::Unknown
    );
    assert!(
        with_engine!(
            engine,
            core,
            core.commit_recognition(&document.0, &work, result)
        )
        .is_err()
    );
    drop(state);
    drop(work);
    browser.replace_document();
    assert!(browser.prepare_open(&document, &selection).is_err());
}

/// PS-C/C3: one application turn must settle sibling candidates together.
#[tokio::test]
async fn ps_c_recognition_settles_siblings_in_one_turn() {
    struct Names;
    impl BoundWorkspaceFormatRecognizer for Names {
        fn recognize(&self, _: &std::path::Path) -> WorkspaceFormatRecognition {
            WorkspaceFormatRecognition::NotTarget
        }
        fn recognize_held(
            &self,
            candidate: &prisena_format_plugin_host::root_handle::HeldCandidate,
        ) -> WorkspaceFormatRecognition {
            candidate.open().unwrap();
            WorkspaceFormatRecognition::NotTarget
        }
    }
    let directory = fixture();
    for name in ["a", "b", "c", "d"] {
        std::fs::write(directory.path().join(name), b"data").unwrap();
    }
    let browser = ps_c::service();
    let document = local(&browser, directory.path()).await;
    let window = first_window_rows(&browser, &document, 4, 4).await.unwrap();
    browser.state.lock().unwrap().recognizer =
        Some(recognition::Recognizer::Local(Arc::new(Names)));
    browser.recognize_next().await;
    let state = browser.state.lock().unwrap();
    let engine = state.engine.as_ref().unwrap();
    let settled = with_engine!(engine, core, {
        core.view(&document.0, &window.view)
            .unwrap()
            .0
            .rows
            .iter()
            .filter(|row| row.wire.recognition == BrowserRecognition::NotTarget)
            .count()
    });
    assert_eq!(settled, 4, "C3: a blocking turn must recognize siblings");
}

#[derive(Clone)]
struct MountedRegistry {
    mount: MountedRootProjection,
    connection: ConnectionProjection,
    acquisitions: Arc<AtomicUsize>,
    revision_override: Arc<Mutex<Option<String>>>,
    authority: Arc<Mutex<ConnectionAuthority>>,
    locked: bool,
}
impl BrowserMountAccess for MountedRegistry {
    async fn reacquire(
        &self,
        intent: crate::connection_registry::SessionAccessIntent,
    ) -> Result<AccessLease, ConnectionAuthorityError> {
        self.acquisitions.fetch_add(1, Ordering::AcqRel);
        if self.locked {
            return Err(ConnectionAuthorityError::CredentialResolutionUnavailable {
                availability: ConnectionAvailability::Locked,
            });
        }
        let resolution = self
            .authority
            .lock()
            .unwrap()
            .begin_reacquire_session(intent)?;
        resolution.resolve().await
    }
    async fn configuration(
        &self,
        mount: &str,
    ) -> Result<(MountedRootProjection, ConnectionProjection), BrowserCommandRefusal> {
        assert_eq!(mount, self.mount.mount_id);
        let mut connection = self.connection.clone();
        if let Some(revision) = self.revision_override.lock().unwrap().clone() {
            connection.connection_revision = revision;
        }
        Ok((self.mount.clone(), connection))
    }
    async fn acquire(&self, _: AccessIntent) -> Result<AccessLease, ConnectionAuthorityError> {
        self.acquisitions.fetch_add(1, Ordering::AcqRel);
        Err(ConnectionAuthorityError::CredentialResolutionUnavailable {
            availability: ConnectionAvailability::Locked,
        })
    }
}

#[tokio::test]
async fn cr2_original_mount_lease_survives_vault_lock_and_preparation_is_deferred() {
    let server = FakeS3::new(1, false).await;
    let (_settings, authority, lease, facts) = access(&server.endpoint).await;
    let snapshot = authority.snapshot();
    let registry = MountedRegistry {
        mount: snapshot.mounted_roots[0].clone(),
        connection: snapshot.connections[0].clone(),
        acquisitions: Arc::new(AtomicUsize::new(0)),
        revision_override: Arc::new(Mutex::new(None)),
        authority: Arc::new(Mutex::new(authority)),
        locked: true,
    };
    let process = Arc::new(crate::ProcessWorkbenchRuntime::default());
    let workbench = Arc::new(process.create_workbench("cr2-mounted-window").unwrap());
    let root = workbench
        .workspace()
        .bind_remote(
            facts,
            "Mounted".into(),
            "s3://bucket/".into(),
            Arc::new(
                crate::remote_discovery::S3DiscoveryClient::from_access_lease(lease.clone())
                    .unwrap(),
            ),
            RemoteRecognition::default(),
        )
        .unwrap();
    let browser = service();
    let document = browser.document();
    let permit = browser.reserve_preparation(&document).unwrap();
    browser
        .prepare_source(
            workbench.clone(),
            document.clone(),
            root.root_id.clone(),
            false,
            &registry,
            &permit,
        )
        .await
        .unwrap();
    assert_eq!(registry.acquisitions.load(Ordering::Acquire), 0);
    assert!(Arc::ptr_eq(
        &browser.mounted_lease(&document, &root.root_id).unwrap(),
        &lease
    ));
    let mut request = observe(1);
    request["root"] = serde_json::json!(root.root_id);
    let (sink, events) = collector();
    let BrowserReceiptOutcome::Observed { view } = outcome(browser.command_deferred(
        &document,
        BrowserCommandKind::Gesture,
        &request,
        Some(sink),
        Ok(()),
    )) else {
        panic!("observed");
    };
    for _ in 0..10 {
        browser.pump();
        tokio::task::yield_now().await;
    }
    assert_eq!(server.requests.load(Ordering::Acquire), 0);
    browser.confirm_receipt(&document, &view).unwrap();
    let mut acknowledged = 0;
    let mut sequence = 2;
    tokio::time::timeout(browser.acquisition_timeout(), async {
        while server.requests.load(Ordering::Acquire) == 0 && !events.lock().unwrap().iter().any(|event| paused(event).is_some()) {
            browser.pump();
            let sent = events.lock().unwrap()[acknowledged..].to_vec();
            acknowledged += sent.len();
            for event in sent {
                if matches!(event.body, BrowserEventBody::Snapshot { snapshot: BrowserSnapshot::Complete { .. } | BrowserSnapshot::End { .. } } | BrowserEventBody::Patch { .. }) {
                    browser.command(&document, BrowserCommandKind::Ack, &serde_json::json!({"requestSequence":sequence,"view":{"lease":event.lease,"epoch":event.epoch},"sequence":event.sequence}), None, Ok(()));
                    sequence += 1;
                }
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(registry.acquisitions.load(Ordering::Acquire), 0);
    assert_eq!(server.requests.load(Ordering::Acquire), 1);
    assert!(!events.lock().unwrap().is_empty());
    browser.replace_document();
    let document = browser.document();
    let permit = browser.reserve_preparation(&document).unwrap();
    browser
        .prepare_source(workbench, document, root.root_id, false, &registry, &permit)
        .await
        .unwrap();
    assert_eq!(registry.acquisitions.load(Ordering::Acquire), 0);
    // A registry event can be delayed: every paid prepare still checks the
    // current native binding before reusing an already issued generation.
    *registry.revision_override.lock().unwrap() = Some("native-edited-revision".into());
    let document = browser.document();
    let root = browser.state.lock().unwrap().root.clone().unwrap();
    let mut request = observe(1);
    request["root"] = serde_json::json!(root);
    let count = server.requests.load(Ordering::Acquire);
    browser.command(
        &document,
        BrowserCommandKind::Gesture,
        &request,
        Some(collector().0),
        Ok(()),
    );
    tokio::time::timeout(browser.acquisition_timeout(), async {
        while !browser.state.lock().unwrap().rebinding {
            browser.pump();
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(server.requests.load(Ordering::Acquire), count);
    assert_eq!(registry.acquisitions.load(Ordering::Acquire), 0);
    assert!(
        lease.authorize_request().is_ok(),
        "browser editing does not revoke the original lease"
    );
    browser.close();
}

#[tokio::test]
async fn cr2_recognition_waits_for_capacity_and_uses_activated_local_interest() {
    let directory = fixture();
    std::fs::write(directory.path().join("a.parquet"), b"PAR1PAR1").unwrap();
    let browser = service();
    let document = local(&browser, directory.path()).await;
    first_window(&browser, &document).await.unwrap();
    tokio::time::timeout(browser.acquisition_timeout(), async {
        // The live Root watcher remains paid while namespace operations idle.
        while {
            let state = browser.state.lock().unwrap();
            state
                .engine
                .as_ref()
                .is_some_and(|engine| with_engine!(engine, core, core.stats().running > 0))
        } {
            browser.pump();
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
    let mut state = browser.state.lock().unwrap();
    let view = state.subscriptions[0].view.clone();
    let mut intent = state.subscriptions[0].intent.clone();
    let engine = state.engine.as_mut().unwrap();
    let account = with_engine!(engine, core, {
        let (projection, _, _) = core.view(&document.0, &view).unwrap();
        Account::observation(&projection.directory, None)
    });
    let budget = browser.runtime.scheduler.policy().scheduler.per_root.bytes;
    let held = browser
        .runtime
        .scheduler
        .reserve(account, LiveResources::default())
        .unwrap();
    let (mut low, mut high) = (0, budget);
    while low < high {
        let next = low + (high - low).div_ceil(2);
        if held.grow_bytes(next).is_ok() {
            low = next;
        } else {
            high = next - 1;
        }
    }
    assert!(
        with_engine!(engine, core, core.next_recognition(&document.0, &view))
            .ok()
            .flatten()
            .is_none()
    );
    assert_eq!(
        with_engine!(
            engine,
            core,
            core.view(&document.0, &view).unwrap().0.rows[0]
                .wire
                .recognition
                .clone()
        ),
        BrowserRecognition::Unknown
    );
    drop(held);
    intent.existing = Some(view.clone());
    intent.directory = BrowserDirectoryRef::ExistingObservation;
    intent.interest = BrowserInterest::VisibleDirectory;
    intent.activation = BrowserActivationIntent::PreserveActivation;
    intent.freshness = BrowserFreshnessDemand::CachedAllowed;
    assert!(matches!(
        run_core_command(&mut state, Command::Observe(Box::new(intent))).unwrap(),
        BrowserReceiptOutcome::Observed { .. }
    ));
    let engine = state.engine.as_mut().unwrap();
    // WP8's already-activated Local Root allows budgeted visible-interest
    // recognition; no gesture promotion or credential acquisition is involved.
    assert!(
        with_engine!(engine, core, core.next_recognition(&document.0, &view))
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn cr2_recognition_follows_the_window_not_every_resident_row() {
    let directory = fixture();
    for name in ["a", "b", "c"] {
        std::fs::write(directory.path().join(name), b"data").unwrap();
    }
    let browser = service();
    let document = local(&browser, directory.path()).await;
    let window = first_window_rows(&browser, &document, 1, 1).await.unwrap();
    let mut state = browser.state.lock().unwrap();
    let engine = state.engine.as_mut().unwrap();
    assert_eq!(
        with_engine!(
            engine,
            core,
            core.view(&document.0, &window.view).unwrap().0.rows.len()
        ),
        3
    );
    let work = with_engine!(
        engine,
        core,
        core.next_recognition(&document.0, &window.view)
    )
    .unwrap()
    .unwrap();
    with_engine!(
        engine,
        core,
        core.commit_recognition(&document.0, &work, BrowserRecognition::NotTarget)
    )
    .unwrap();
    assert!(
        with_engine!(
            engine,
            core,
            core.next_recognition(&document.0, &window.view)
        )
        .unwrap()
        .is_none()
    );
}

// Coordinator review regressions, migrated from the native R1–R6 reproductions.
// ---------------------------------------------------------------------------

fn review_runtime() -> Arc<Runtime> {
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    Arc::new(Runtime {
        scheduler: Scheduler::new(policy, clock.now()),
        clock,
    })
}

fn review_observe(sequence: u64, root: &str) -> serde_json::Value {
    let mut request = observe(sequence);
    request["root"] = serde_json::json!(root);
    request
}

async fn review_install(
    browser: &ApplicationBrowser,
    root: &str,
    path: &std::path::Path,
) -> BrowserDocument {
    let document = browser.document();
    browser.select_root(&document, root).unwrap();
    browser
        .install_local(
            &document,
            root,
            path.canonicalize().unwrap(),
            browser.preparation_version(),
        )
        .await
        .unwrap();
    document
}

/// Pumps one window until it shows a nonempty window or the budget ends.
async fn review_rows(
    browser: &ApplicationBrowser,
    document: &BrowserDocument,
    events: &Arc<Mutex<Vec<BrowserEvent>>>,
    mut sequence: u64,
    budget: Duration,
) -> (usize, Vec<BrowserErrorCode>) {
    let deadline = std::time::Instant::now() + budget;
    let mut rows = 0;
    let mut codes = Vec::new();
    while std::time::Instant::now() < deadline && rows == 0 {
        browser.pump();
        let received = std::mem::take(&mut *events.lock().unwrap());
        for event in received {
            if let Some(code) = paused(&event) {
                codes.push(code);
            }
            match &event.body {
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Complete { window },
                } => rows = rows.max(window.entries.len()),
                BrowserEventBody::Patch { patch } => rows = rows.max(patch.order.len()),
                _ => {}
            }
            if matches!(
                event.body,
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Complete { .. } | BrowserSnapshot::End { .. }
                } | BrowserEventBody::Patch { .. }
            ) || matches!(&event.body, BrowserEventBody::Status { status } if status.committed_view.is_some())
            {
                browser.command(
                    document,
                    BrowserCommandKind::Ack,
                    &serde_json::json!({"requestSequence":sequence,"view":{"lease":event.lease,"epoch":event.epoch},"sequence":event.sequence}),
                    None,
                    Ok(()),
                );
                sequence += 1;
            }
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    (rows, codes)
}

/// R1: one Window that never confirms receipts must not starve another Window.
#[tokio::test]
async fn review_unconfirmed_receipts_do_not_starve_another_window() {
    let runtime = review_runtime();
    let (dir_a, dir_b) = (fixture(), fixture());
    for name in ["a.parquet", "b.parquet"] {
        std::fs::write(dir_b.path().join(name), b"PAR1PAR1").unwrap();
    }
    let a = ApplicationBrowser::with_runtime(runtime.clone()).unwrap();
    let b = ApplicationBrowser::with_runtime(runtime.clone()).unwrap();
    let doc_a = review_install(&a, "root-review-a", dir_a.path()).await;
    let doc_b = review_install(&b, "root-review-b", dir_b.path()).await;
    let queue_cap = runtime.scheduler.policy().scheduler.process.tasks as u64;
    let mut held = 0;
    for n in 1..=queue_cap {
        // The facade path: a new lease is deferred until its receipt is confirmed.
        if matches!(
            outcome(a.command_deferred(
                &doc_a,
                BrowserCommandKind::Gesture,
                &review_observe(n, "root-review-a"),
                Some(Arc::new(|_| true)),
                Ok(()),
            )),
            BrowserReceiptOutcome::Observed { .. }
        ) {
            held += 1;
        }
    }
    let (sink, events) = collector();
    let BrowserReceiptOutcome::Observed { view } = outcome(b.command_deferred(
        &doc_b,
        BrowserCommandKind::Gesture,
        &review_observe(1, "root-review-b"),
        Some(sink),
        Ok(()),
    )) else {
        panic!("window B observe");
    };
    b.confirm_receipt(&doc_b, &view).unwrap();
    let (rows, codes) = review_rows(&b, &doc_b, &events, 2, Duration::from_secs(3)).await;
    println!(
        "R1: window A held {held} unconfirmed leases (process queue cap {queue_cap}); window B rows={rows} paused={codes:?}"
    );
    assert!(
        rows > 0,
        "window B starved by window A's unconfirmed leases: rows={rows}, paused={codes:?}"
    );
}

#[derive(Default)]
struct ReviewClock(std::sync::atomic::AtomicU64);
impl BrowserClock for ReviewClock {
    fn now(&self) -> Tick {
        Tick(self.0.load(Ordering::Acquire))
    }
}
#[tokio::test]
async fn review_unconfirmed_leases_have_owner_cap_and_expire_with_payment() {
    let clock = Arc::new(ReviewClock::default());
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let browser = ApplicationBrowser::with_runtime(Arc::new(Runtime {
        scheduler: Scheduler::new(policy, clock.now()),
        clock: clock.clone(),
    }))
    .unwrap();
    let directory = fixture();
    let doc = review_install(&browser, "root-review-expiry", directory.path()).await;
    let mut views = Vec::new();
    let cap = browser.runtime.scheduler.policy().ipc.unconfirmed_per_owner as u64;
    for n in 1..=cap + 1 {
        if let BrowserReceiptOutcome::Observed { view } = outcome(browser.command_deferred(
            &doc,
            BrowserCommandKind::Gesture,
            &review_observe(n, "root-review-expiry"),
            Some(Arc::new(|_| true)),
            Ok(()),
        )) {
            views.push(view);
        }
    }
    assert_eq!(
        views.len(),
        32,
        "coordinator proposal: per-owner unconfirmed cap"
    );
    let paid = browser.runtime.scheduler.usage().bytes;
    clock.0.store(
        browser
            .runtime
            .scheduler
            .policy()
            .ipc
            .confirmation_timeout
            .as_millis() as u64
            + 1,
        Ordering::Release,
    );
    browser.pump();
    assert!(browser.runtime.scheduler.usage().bytes < paid);
    for view in views {
        assert!(browser.confirm_receipt(&doc, &view).is_err());
    }
    let response = browser.command_deferred(
        &doc,
        BrowserCommandKind::Gesture,
        &review_observe(cap + 2, "root-review-expiry"),
        Some(Arc::new(|_| true)),
        Ok(()),
    );
    assert!(matches!(
        outcome(response),
        BrowserReceiptOutcome::Observed { .. }
    ));
}

#[tokio::test]
async fn review_confirmation_deadline_retires_an_otherwise_valid_lease() {
    let clock = Arc::new(ReviewClock::default());
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let browser = ApplicationBrowser::with_runtime(Arc::new(Runtime {
        scheduler: Scheduler::new(policy, clock.now()),
        clock: clock.clone(),
    }))
    .unwrap();
    let directory = fixture();
    let doc = review_install(&browser, "root-review-deadline", directory.path()).await;
    let BrowserReceiptOutcome::Observed { view } = outcome(browser.command_deferred(
        &doc,
        BrowserCommandKind::Gesture,
        &review_observe(1, "root-review-deadline"),
        Some(Arc::new(|_| true)),
        Ok(()),
    )) else {
        panic!("observe");
    };
    let before = browser.runtime.scheduler.usage().bytes;
    clock.0.store(
        browser
            .runtime
            .scheduler
            .policy()
            .ipc
            .confirmation_timeout
            .as_millis() as u64
            + 1,
        Ordering::Release,
    );
    browser.pump();
    assert!(
        browser.confirm_receipt(&doc, &view).is_err(),
        "expired confirmation cannot start I/O"
    );
    assert!(
        browser.runtime.scheduler.usage().bytes < before,
        "expired lease and intent payments retire"
    );
}

/// R2: one Window's gestures must not spend another Window's foreground rate.
#[tokio::test]
async fn review_gesture_rate_is_per_window() {
    let runtime = review_runtime();
    let (dir_a, dir_b) = (fixture(), fixture());
    let a = ApplicationBrowser::with_runtime(runtime.clone()).unwrap();
    let b = ApplicationBrowser::with_runtime(runtime.clone()).unwrap();
    let doc_a = review_install(&a, "root-review-a", dir_a.path()).await;
    let doc_b = review_install(&b, "root-review-b", dir_b.path()).await;
    let cap = runtime
        .scheduler
        .policy()
        .scheduler
        .foreground_direct
        .requests_per_interval as u64;
    for n in 1..=cap {
        let mut request = review_observe(n, "root-review-a");
        request["existing"] = serde_json::json!({"lease":"lease-999999999","epoch":1});
        request["directory"] = serde_json::json!({"kind":"existingObservation"});
        let _ = a.command(&doc_a, BrowserCommandKind::Gesture, &request, None, Ok(()));
    }
    let receipt = b.command(
        &doc_b,
        BrowserCommandKind::Gesture,
        &review_observe(1, "root-review-b"),
        Some(Arc::new(|_| true)),
        Ok(()),
    );
    println!("R2: window B first gesture after A spent {cap}: {receipt:?}");
    assert!(
        matches!(outcome(receipt), BrowserReceiptOutcome::Observed { .. }),
        "window B's first gesture was refused by window A's spending"
    );
}

/// R3: one Window's preparation permits must not exhaust another Window's.
#[tokio::test]
async fn review_preparation_permits_are_per_window() {
    let runtime = review_runtime();
    let a = ApplicationBrowser::with_runtime(runtime.clone()).unwrap();
    let b = ApplicationBrowser::with_runtime(runtime.clone()).unwrap();
    let (doc_a, doc_b) = (a.document(), b.document());
    let mut permits = Vec::new();
    while let Ok(permit) = a.reserve_preparation(&doc_a) {
        permits.push(permit);
        if permits.len() > 1024 {
            break;
        }
    }
    let result = b.reserve_preparation(&doc_b);
    println!(
        "R3: window A holds {} preparation permits; window B reserve ok={}",
        permits.len(),
        result.is_ok()
    );
    assert!(
        result.is_ok(),
        "window B cannot prepare while window A holds its permits"
    );
}

/// R5: BackgroundRecognition's requests_per_interval should bound a burst.
#[tokio::test]
async fn review_recognition_burst_respects_requests_per_interval() {
    let browser = service();
    let policy = browser.runtime.scheduler.policy();
    let cap = policy
        .scheduler
        .background_recognition
        .requests_per_interval;
    // One window holds more candidates than the class admits per interval.
    let items = (cap as usize + 10).min(policy.projection.ui_window.count);
    assert!(
        items > cap as usize,
        "the fixture must exceed the class rate"
    );
    let directory = fixture();
    for item in 0..items {
        std::fs::write(
            directory.path().join(format!("f-{item:03}.parquet")),
            b"PAR1PAR1",
        )
        .unwrap();
    }
    let document = local(&browser, directory.path()).await;
    let window = first_window_rows(&browser, &document, items, items)
        .await
        .unwrap();
    // The scheduler's rate window is fixed and process-wide: it opens at the
    // first admission after the previous one expired. Wait out whatever
    // window the setup opened, so the burst's first admission opens a fresh
    // one and the count is per window (WP-P review F7).
    let interval = policy.scheduler.rate_interval;
    tokio::time::sleep(interval).await;
    let started = std::time::Instant::now();
    let mut admitted = 0u32;
    {
        let mut state = browser.state.lock().unwrap();
        let engine = state.engine.as_mut().unwrap();
        loop {
            let Some(work) = with_engine!(
                engine,
                core,
                core.next_recognition(&document.0, &window.view)
            )
            .ok()
            .flatten() else {
                break;
            };
            admitted += 1;
            with_engine!(
                engine,
                core,
                core.commit_recognition(&document.0, &work, BrowserRecognition::NotTarget)
            )
            .unwrap();
        }
    }
    let elapsed = started.elapsed();
    println!(
        "R5: {admitted} recognitions admitted in {elapsed:?}; BackgroundRecognition requests_per_interval={cap}"
    );
    // Every window the burst touched admits at most `cap`; a burst shorter
    // than one interval stays in the window its first admission opened.
    let windows = u32::try_from(elapsed.as_nanos() / interval.as_nanos())
        .unwrap_or(u32::MAX)
        .saturating_add(1);
    assert!(
        admitted <= cap.saturating_mul(windows),
        "recognition burst exceeded the class rate: {admitted} > {cap} per window \
         ({windows} window(s) in {elapsed:?})"
    );
    tokio::time::sleep(browser.runtime.scheduler.policy().scheduler.rate_interval).await;
    let mut state = browser.state.lock().unwrap();
    let engine = state.engine.as_mut().unwrap();
    assert!(
        with_engine!(
            engine,
            core,
            core.next_recognition(&document.0, &window.view)
        )
        .unwrap()
        .is_some(),
        "rate interval restores admission"
    );
}

/// WP-P review F1 / card C4(c), regression: a recognized row of an UNCHANGED
/// file keeps its recognition through the next periodic calibration. Before
/// the fix `projection.rs` rebuilt the `BrowserEntry` with `recognition:
/// Unknown` on Newer evidence; the Explorer offers the format mark and Open
/// only for `candidates` (`StorageBrowserTree.tsx`), so both disappeared at
/// every visible calibration (5 s) until recognition ran again. Failed on
/// `de48fcb6`.
#[tokio::test]
async fn wpp_review_calibration_keeps_recognition_of_an_unchanged_row() {
    let directory = fixture();
    std::fs::write(directory.path().join("a.parquet"), b"PAR1PAR1").unwrap();
    let browser = service();
    let document = local(&browser, directory.path()).await;
    first_window(&browser, &document).await.unwrap();
    let selection = first_selection(&browser, &document);
    let BrowserOpenSelection::CurrentNameBinding { view, .. } = &selection else {
        unreachable!()
    };
    let candidates = BrowserRecognition::Candidates {
        candidates: vec![BrowserFormatCandidate {
            format_id: "parquet".into(),
            callability: BrowserQualificationState::Unknown,
        }],
    };
    // Let the first Pass finish: the change we wait for below must be a
    // later calibration, not this Pass's own End.
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            browser.pump();
            {
                let state = browser.state.lock().unwrap();
                let engine = state.engine.as_ref().unwrap();
                let settled = with_engine!(engine, core, {
                    let (_, reconcile, _) = core.view(&document.0, view).unwrap();
                    core.stats().running == 0
                        && reconcile.applied.is_some()
                        && matches!(
                            reconcile.coverage.traversal,
                            BrowserTraversal::CompletedTraversal { .. }
                        )
                });
                if settled {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the first Pass completes");
    let started = std::time::Instant::now();
    let before = {
        let mut state = browser.state.lock().unwrap();
        let engine = state.engine.as_mut().unwrap();
        let work = with_engine!(engine, core, core.next_recognition(&document.0, view))
            .unwrap()
            .unwrap();
        with_engine!(
            engine,
            core,
            core.commit_recognition(&document.0, &work, candidates.clone())
        )
        .unwrap();
        with_engine!(engine, core, {
            let (projection, reconcile, _) = core.view(&document.0, view).unwrap();
            assert_eq!(projection.rows[0].wire.recognition, candidates);
            reconcile.applied.as_ref().map(|a| a.sequence)
        })
    };
    // Pump (no recognizer is installed, so nothing re-recognizes) until the
    // periodic calibration has re-observed the same, unchanged entry.
    let (recognition, modified) = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            browser.pump();
            {
                let state = browser.state.lock().unwrap();
                let engine = state.engine.as_ref().unwrap();
                let observed = with_engine!(engine, core, {
                    let (projection, reconcile, _) = core.view(&document.0, view).unwrap();
                    (reconcile.applied.as_ref().map(|a| a.sequence) != before).then(|| {
                        (
                            projection.rows[0].wire.recognition.clone(),
                            projection.rows[0].wire.modified.clone(),
                        )
                    })
                });
                if let Some(observed) = observed {
                    break observed;
                }
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("a periodic calibration re-observed the directory");
    println!(
        "WPP_REVIEW calibration re-observed the row after {:?}; recognition={recognition:?}",
        started.elapsed()
    );
    assert_eq!(
        recognition, candidates,
        "the unchanged file (modified {modified:?}) lost its recognition, so its format mark \
         and Open, at a periodic calibration"
    );
}

/// WP-P review F5, regression: a non-gesture Observe, which the WebView may
/// send, selects no class above visibleDirectory. On `de48fcb6` it could
/// select BackgroundCalibration (only ForegroundDirect was refused in
/// `decode_command`), which admits 512 requests per interval for Local
/// rescans, above visibleDirectory (256) and expandedDirectory (128); remote
/// LIST/READDIR requests are admitted at the lease's class. Failed on
/// `de48fcb6`.
#[test]
fn wpp_review_webview_selectable_classes_do_not_outrank_visible_rate() {
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let visible = policy.scheduler.visible_directory.requests_per_interval;
    for interest in [
        "expandedDirectory",
        "backgroundCalibration",
        "backgroundRecognition",
    ] {
        let mut payload = observe(1);
        payload["interest"] = interest.into();
        let Ok(Command::Observe(request)) = decode_command(BrowserCommandKind::Observe, &payload)
        else {
            continue;
        };
        let rate = match request.interest {
            BrowserInterest::ForegroundDirect => policy.scheduler.foreground_direct,
            BrowserInterest::VisibleDirectory => policy.scheduler.visible_directory,
            BrowserInterest::ExpandedDirectory => policy.scheduler.expanded_directory,
            BrowserInterest::BackgroundCalibration => policy.scheduler.background_calibration,
            BrowserInterest::BackgroundRecognition => policy.scheduler.background_recognition,
        }
        .requests_per_interval;
        assert!(
            rate <= visible,
            "a WebView Observe with interest {interest} gets {rate} requests per interval, \
             above visibleDirectory's {visible}"
        );
    }
}

/// R4: a later preparation timeout must not wedge an installed S3 generation.
#[tokio::test]
async fn review_cancel_preparation_does_not_wedge_installed_s3() {
    let server = FakeS3::new(1, false).await;
    let (_settings, authority, lease, facts) = access(&server.endpoint).await;
    let snapshot = authority.snapshot();
    let registry = MountedRegistry {
        mount: snapshot.mounted_roots[0].clone(),
        connection: snapshot.connections[0].clone(),
        acquisitions: Arc::new(AtomicUsize::new(0)),
        revision_override: Arc::new(Mutex::new(None)),
        authority: Arc::new(Mutex::new(authority)),
        locked: false,
    };
    let process = Arc::new(crate::ProcessWorkbenchRuntime::default());
    let workbench = Arc::new(process.create_workbench("review-cancel-window").unwrap());
    let root = workbench
        .workspace()
        .bind_remote(
            facts,
            "Mounted".into(),
            "s3://bucket/".into(),
            Arc::new(
                crate::remote_discovery::S3DiscoveryClient::from_access_lease(lease.clone())
                    .unwrap(),
            ),
            RemoteRecognition::default(),
        )
        .unwrap();
    let browser = service();
    let document = browser.document();
    let permit = browser.reserve_preparation(&document).unwrap();
    browser
        .prepare_source(
            workbench.clone(),
            document.clone(),
            root.root_id.clone(),
            false,
            &registry,
            &permit,
        )
        .await
        .unwrap();
    drop(permit);
    // Facade timeout of an unrelated, later observe's preparation.
    browser.cancel_preparation(&document, browser.preparation_version());
    // The user's next gesture asks native to prepare again.
    let permit = browser.reserve_preparation(&document).unwrap();
    browser
        .prepare_source(
            workbench.clone(),
            document.clone(),
            root.root_id.clone(),
            true,
            &registry,
            &permit,
        )
        .await
        .unwrap();
    drop(permit);
    let mut request = observe(1);
    request["root"] = serde_json::json!(root.root_id);
    let (sink, events) = collector();
    let BrowserReceiptOutcome::Observed { view } = outcome(browser.command_deferred(
        &document,
        BrowserCommandKind::Gesture,
        &request,
        Some(sink),
        Ok(()),
    )) else {
        panic!("observed");
    };
    browser.confirm_receipt(&document, &view).unwrap();
    let dispatched = tokio::time::timeout(Duration::from_secs(5), async {
        while server.requests.load(Ordering::Acquire) == 0 {
            browser.pump();
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
    let codes: Vec<_> = events.lock().unwrap().iter().filter_map(paused).collect();
    let states: Vec<String> = events
        .lock()
        .unwrap()
        .iter()
        .map(|event| match &event.body {
            BrowserEventBody::Status { status } => {
                format!("status:{:?}", status.state.freshness.state)
            }
            BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::Complete { window },
            } => format!(
                "complete:{}:{:?}",
                window.entries.len(),
                window.status.freshness.state
            ),
            BrowserEventBody::Patch { patch } => format!(
                "patch:{}:{:?}",
                patch.order.len(),
                patch.status.freshness.state
            ),
            other => format!("{other:?}").chars().take(60).collect(),
        })
        .collect();
    println!("R4 events: {states:?}");
    println!(
        "R4: dispatched={} http_requests={} paused={codes:?}",
        dispatched.is_ok(),
        server.requests.load(Ordering::Acquire)
    );
    browser.close();
    assert!(
        dispatched.is_ok(),
        "installed S3 generation never dispatches after an unrelated preparation timeout: {codes:?}"
    );
}

/// R4 control: identical flow without the unrelated preparation timeout.
#[tokio::test]
async fn review_cancel_control_without_timeout_dispatches() {
    let server = FakeS3::new(1, false).await;
    let (_settings, authority, lease, facts) = access(&server.endpoint).await;
    let snapshot = authority.snapshot();
    let registry = MountedRegistry {
        mount: snapshot.mounted_roots[0].clone(),
        connection: snapshot.connections[0].clone(),
        acquisitions: Arc::new(AtomicUsize::new(0)),
        revision_override: Arc::new(Mutex::new(None)),
        authority: Arc::new(Mutex::new(authority)),
        locked: false,
    };
    let process = Arc::new(crate::ProcessWorkbenchRuntime::default());
    let workbench = Arc::new(process.create_workbench("review-cancel-control").unwrap());
    let root = workbench
        .workspace()
        .bind_remote(
            facts,
            "Mounted".into(),
            "s3://bucket/".into(),
            Arc::new(
                crate::remote_discovery::S3DiscoveryClient::from_access_lease(lease.clone())
                    .unwrap(),
            ),
            RemoteRecognition::default(),
        )
        .unwrap();
    let browser = service();
    let document = browser.document();
    let permit = browser.reserve_preparation(&document).unwrap();
    browser
        .prepare_source(
            workbench.clone(),
            document.clone(),
            root.root_id.clone(),
            false,
            &registry,
            &permit,
        )
        .await
        .unwrap();
    drop(permit);
    // Facade timeout of an unrelated, later observe's preparation.
    // The user's next gesture asks native to prepare again.
    let permit = browser.reserve_preparation(&document).unwrap();
    browser
        .prepare_source(
            workbench.clone(),
            document.clone(),
            root.root_id.clone(),
            true,
            &registry,
            &permit,
        )
        .await
        .unwrap();
    drop(permit);
    // Native vault lock hints cannot gate an anonymous S3 Binding.
    browser.credentials_locked();
    let mut request = observe(1);
    request["root"] = serde_json::json!(root.root_id);
    let (sink, events) = collector();
    let BrowserReceiptOutcome::Observed { view } = outcome(browser.command_deferred(
        &document,
        BrowserCommandKind::Gesture,
        &request,
        Some(sink),
        Ok(()),
    )) else {
        panic!("observed");
    };
    browser.confirm_receipt(&document, &view).unwrap();
    let dispatched = tokio::time::timeout(Duration::from_secs(5), async {
        while server.requests.load(Ordering::Acquire) == 0 {
            browser.pump();
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
    let codes: Vec<_> = events.lock().unwrap().iter().filter_map(paused).collect();
    println!(
        "R4-control: dispatched={} http_requests={} paused={codes:?}",
        dispatched.is_ok(),
        server.requests.load(Ordering::Acquire)
    );
    browser.close();
    assert!(
        dispatched.is_ok(),
        "installed S3 generation never dispatches after an unrelated preparation timeout: {codes:?}"
    );
}

#[tokio::test]
async fn review_core_unrecorded_refusal_does_not_poison_next_command() {
    let directory = fixture();
    let browser = service();
    let doc = local(&browser, directory.path()).await;
    let BrowserReceiptOutcome::Observed { view } = outcome(browser.command(
        &doc,
        BrowserCommandKind::Observe,
        &observe(1),
        Some(collector().0),
        Ok(()),
    )) else {
        panic!("initial");
    };
    let mut large = observe(2);
    large["existing"] = serde_json::to_value(view).unwrap();
    large["directory"] = serde_json::json!({"kind":"existingObservation"});
    large["pins"]["selected"] = serde_json::json!(
        (0..MAX_BROWSER_PIN_INTENTS)
            .map(|n| format!("e{n:04}{}", "x".repeat(MAX_BROWSER_REFERENCE_BYTES - 5)))
            .collect::<Vec<_>>()
    );
    let limit = browser.runtime.scheduler.policy().ipc.request_payload_bytes;
    while serde_json::to_vec(&(BrowserCommandKind::Gesture, &large))
        .unwrap()
        .len()
        > limit
    {
        let pins = large["pins"]["selected"].as_array_mut().unwrap();
        let value = pins
            .iter_mut()
            .rev()
            .find(|v| v.as_str().unwrap().len() > 10)
            .unwrap();
        let mut text = value.as_str().unwrap().to_owned();
        text.pop();
        *value = serde_json::json!(text);
    }
    assert_eq!(
        serde_json::to_vec(&(BrowserCommandKind::Gesture, &large))
            .unwrap()
            .len(),
        limit
    );
    assert_eq!(
        serde_json::to_vec(&decode_command(BrowserCommandKind::Gesture, &large).unwrap())
            .unwrap()
            .len(),
        limit + 1
    );
    assert!(matches!(
        outcome(browser.command(&doc, BrowserCommandKind::Gesture, &large, None, Ok(()))),
        BrowserReceiptOutcome::Refused { .. }
    ));
    assert!(
        matches!(
            outcome(browser.command(
                &doc,
                BrowserCommandKind::Observe,
                &observe(3),
                Some(collector().0),
                Ok(())
            )),
            BrowserReceiptOutcome::Observed { .. }
        ),
        "next small request must still be sequenced"
    );
}

#[tokio::test]
async fn review_rebinding_failure_fences_old_open_authority() {
    let directory = fixture();
    std::fs::write(directory.path().join("file.parquet"), b"PAR1PAR1").unwrap();
    let browser = service();
    let doc = local(&browser, directory.path()).await;
    first_window(&browser, &doc).await.unwrap();
    tokio::time::timeout(browser.acquisition_timeout(), async {
        // The live Root watcher remains paid while namespace operations idle.
        while {
            let state = browser.state.lock().unwrap();
            state
                .engine
                .as_ref()
                .is_some_and(|engine| with_engine!(engine, core, core.stats().running > 0))
        } {
            browser.pump();
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
    let selection = first_selection(&browser, &doc);
    drop(browser.prepare_open(&doc, &selection).unwrap());
    let held = {
        let state = browser.state.lock().unwrap();
        let engine = state.engine.as_ref().unwrap();
        let view = &state.subscriptions[0].view;
        let account = with_engine!(
            engine,
            core,
            Account::observation(&core.view(&doc.0, view).unwrap().0.directory, None)
        );
        browser
            .runtime
            .scheduler
            .reserve(account, LiveResources::default())
            .unwrap()
    };
    let (mut low, mut high) = (
        0,
        browser.runtime.scheduler.policy().scheduler.per_root.bytes,
    );
    while low < high {
        let next = low + (high - low).div_ceil(2);
        if held.grow_bytes(next).is_ok() {
            low = next;
        } else {
            high = next - 1;
        }
    }
    browser.configuration_changed();
    drop(held);
    assert!(
        browser.prepare_open(&doc, &selection).is_err(),
        "a failed core rebind must not leave old rows openable"
    );
}

#[test]
fn review_open_refusals_do_not_flatten_capacity_revocation_and_changed_rows() {
    assert_eq!(
        open_refusal_code(&unavailable(BrowserErrorCode::Limit)),
        "storageBrowserCapacityUnavailable"
    );
    assert_eq!(
        open_refusal_code(&unavailable(BrowserErrorCode::Revoked)),
        "storageBrowserRevoked"
    );
    assert_eq!(
        open_refusal_code(&BrowserCommandRefusal::StaleDirectoryBinding),
        "storageBrowserEntryChanged"
    );
}

#[tokio::test]
async fn review_open_after_revoke_preserves_the_revocation_issue() {
    let server = FakeS3::new(1, false).await;
    let (_settings, _authority, lease, facts) = access(&server.endpoint).await;
    let browser = service();
    let doc = browser.document();
    browser.select_root(&doc, "root-test").unwrap();
    browser
        .install_s3(&doc, "root-test", lease, browser.preparation_version())
        .unwrap();
    first_window(&browser, &doc).await.unwrap();
    let selection = first_selection(&browser, &doc);
    browser.revoke_revision(&facts.connection_revision);
    assert!(
        matches!(browser.prepare_open(&doc, &selection), Err(BrowserCommandRefusal::Unavailable { issue }) if issue.code == BrowserErrorCode::Revoked)
    );
}

#[tokio::test]
async fn review_delivery_rearms_the_production_pump_without_waiting_for_timer() {
    let directory = fixture();
    let browser = service();
    let doc = local(&browser, directory.path()).await;
    // Keep this generic delivery test's explicit ManualOnly fixture. WP8's
    // activated Local policy otherwise starts real source work on Observe.
    {
        let mut state = browser.state.lock().unwrap();
        let root = state.root.clone().unwrap();
        let registration = registration(&doc, root.clone(), state.mount, None);
        let engine = state.engine.as_mut().unwrap();
        with_engine!(engine, core, core.remove_root(doc.0.window, &root));
        with_engine!(engine, core, core.register_root(registration)).unwrap();
    }
    let (sink, events) = collector();
    browser.command(
        &doc,
        BrowserCommandKind::Observe,
        &observe(1),
        Some(sink),
        Ok(()),
    );
    browser.wake.notified().await; // consume the command's wake; ManualOnly starts no Driver
    browser.pump();
    assert!(!events.lock().unwrap().is_empty());
    tokio::time::timeout(browser.pump_interval() / 2, browser.wake.notified())
        .await
        .expect("delivery schedules the next bounded turn");
    browser.pump();
    assert!(
        tokio::time::timeout(browser.pump_interval() / 2, browser.wake.notified())
            .await
            .is_err(),
        "idle pump must not busy-wait"
    );
}

/// R6: production pump pacing (start()) for one segmented maximum window.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "production-pump measurement; run with --ignored --nocapture"]
async fn review_production_pump_paces_segmented_snapshot() {
    let directory = fixture();
    let browser = service();
    let rows = browser
        .runtime
        .scheduler
        .policy()
        .projection
        .ui_window
        .count;
    for item in 0..rows {
        std::fs::write(directory.path().join(format!("item-{item:06}")), b"test").unwrap();
    }
    let document = local(&browser, directory.path()).await;
    let (sink, events) = collector();
    let mut request = observe(1);
    request["windowRows"] = serde_json::json!(rows);
    assert!(matches!(
        outcome(browser.command(
            &document,
            BrowserCommandKind::Gesture,
            &request,
            Some(sink),
            Ok(())
        )),
        BrowserReceiptOutcome::Observed { .. }
    ));
    browser.start();
    let started = std::time::Instant::now();
    let mut log = Vec::new();
    let mut sequence = 2u64;
    let mut done = false;
    let mut staged_rows = 0;
    while started.elapsed() < Duration::from_secs(20) && !done {
        for event in std::mem::take(&mut *events.lock().unwrap()) {
            let at = started.elapsed().as_millis();
            let kind = match &event.body {
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Begin { total_rows, .. },
                } => {
                    staged_rows = *total_rows as usize;
                    "begin".to_string()
                }
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Chunk { entries, .. },
                } => format!("chunk{}", entries.len()),
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::End { .. },
                } => {
                    done = staged_rows == rows;
                    "end".to_string()
                }
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Complete { window },
                } => {
                    if window.entries.len() == rows {
                        done = true;
                    }
                    format!("complete{}", window.entries.len())
                }
                BrowserEventBody::Patch { patch } => {
                    done = patch.order.len() == rows;
                    format!("patch{}", patch.order.len())
                }
                BrowserEventBody::Status { .. } => "status".to_string(),
                BrowserEventBody::Snapshot { .. } => "snapshot-other".to_string(),
                BrowserEventBody::ResetRequired { reset } => {
                    browser.command(
                        &document,
                        BrowserCommandKind::Reset,
                        &serde_json::to_value(BrowserResetRequest {
                            request_sequence: sequence,
                            view: BrowserViewRef {
                                lease: event.lease.clone(),
                                epoch: event.epoch,
                            },
                            last_applied_sequence: event.sequence,
                            reason: reset.reason,
                            reset_id: Some(reset.reset_id.clone()),
                        })
                        .unwrap(),
                        None,
                        Ok(()),
                    );
                    sequence += 1;
                    format!("reset:{:?}", reset.reason)
                }
            };
            log.push(format!("{at}ms:{kind}"));
            if matches!(
                event.body,
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Complete { .. } | BrowserSnapshot::End { .. }
                } | BrowserEventBody::Patch { .. }
            ) || matches!(&event.body, BrowserEventBody::Status { status } if status.committed_view.is_some())
            {
                browser.command(&document, BrowserCommandKind::Ack, &serde_json::json!({"requestSequence":sequence,"view":{"lease":event.lease,"epoch":event.epoch},"sequence":event.sequence}), None, Ok(()));
                sequence += 1;
            }
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    println!(
        "R6: rows={rows} pump_interval={:?} events={log:?}",
        browser.pump_interval()
    );
    browser.close();
    assert!(
        done,
        "production pump must deliver the complete maximum window"
    );
}

#[tokio::test]
async fn review_registry_read_failure_keeps_rows_and_publishes_recovery() {
    let directory = fixture();
    std::fs::write(directory.path().join("file"), b"x").unwrap();
    let browser = service();
    let doc = local(&browser, directory.path()).await;
    let (sink, events) = collector();
    let BrowserReceiptOutcome::Observed { view } = outcome(browser.command(
        &doc,
        BrowserCommandKind::Gesture,
        &observe(1),
        Some(sink),
        Ok(()),
    )) else {
        panic!("observe");
    };
    assert!(
        review_rows(&browser, &doc, &events, 2, Duration::from_secs(2))
            .await
            .0
            > 0
    );
    browser.registry_unavailable("root-test");
    browser.pump();
    let state = browser.state.lock().unwrap();
    let engine = state
        .engine
        .as_ref()
        .expect("read failure is not Root removal");
    assert!(!with_engine!(
        engine,
        core,
        core.view(&doc.0, &view).unwrap().0.rows.is_empty()
    ));
    assert!(
        events
            .lock()
            .unwrap()
            .iter()
            .any(|event| paused(event) == Some(BrowserErrorCode::UnknownCause))
    );
}

#[test]
#[ignore = "migration measurement contract; run explicitly"]
fn review_migration_report_has_heap_and_local_operation_measurements() {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "workspace_browser::application::migration_tests::wp7_migration_comparison",
            "--ignored",
            "--nocapture",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let records: Vec<serde_json::Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    assert_eq!(records.len(), 3);
    for record in &records {
        assert_eq!(
            record["measurement_scope"],
            "current Browser only; no fresh legacy comparison"
        );
        assert!(record.get("legacy_peak_heap_bytes").is_none());
        assert!(
            record["new_peak_heap_bytes"]
                .as_u64()
                .is_some_and(|n| n > 0)
        );
        assert_eq!(record["new_pump"], "start");
    }
    let local = records.iter().find(|r| r["source"] == "Local").unwrap();
    let current_operations = &local["new_local_ops"];
    assert!(
        current_operations["directory_opens"]
            .as_u64()
            .is_some_and(|n| n > 0)
    );
    assert!(
        current_operations["read_calls"]
            .as_u64()
            .is_some_and(|n| n > 0)
    );
    assert!(
        current_operations["entries"]
            .as_u64()
            .is_some_and(|n| n >= 50)
    );
    assert!(
        current_operations["stat_calls"]
            .as_u64()
            .is_some_and(|n| n > 0)
    );
}
