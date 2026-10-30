//! Reproducible loopback/temporary-directory measurements, not native acceptance.
use super::tests::{fixture, local, observe, outcome, service};
use super::*;
use crate::application_settings::*;
use crate::connection_registry::*;
use crate::workspace_root::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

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
        transport: TransportSecurity::HttpCleartext,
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
    let (sink, events) = collector();
    let started = std::time::Instant::now();
    let mut request = observe(1);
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
    let mut sequence = 2;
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
        browser.pump();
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
            ) {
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
#[ignore = "measurement: cargo test -p prisena-core --locked wp7_migration_comparison -- --ignored --nocapture"]
async fn wp7_migration_comparison() {
    let directory = fixture();
    for item in 0..10_000 {
        std::fs::write(
            directory.path().join(format!("file-{item:06}.parquet")),
            b"PAR1PAR1",
        )
        .unwrap();
    }
    let registry = Arc::new(SelectedWorkspaceRegistry::default());
    let root = registry
        .bind_local(directory.path().canonicalize().unwrap(), &NoFormats)
        .unwrap();
    let old = registry.clone();
    let started = std::time::Instant::now();
    let page = tokio::task::spawn_blocking(move || old.list(&root.root_id, None, None, Some(50)))
        .await
        .unwrap()
        .unwrap();
    let old_ms = started.elapsed().as_secs_f64() * 1000.0;
    let browser = service();
    let document = local(&browser, directory.path()).await;
    let (new_ms, paid, rows) = first_window(&browser, &document).await.unwrap();
    println!(
        "{}",
        serde_json::json!({"source":"Local", "items":10000, "legacy_first_ms":old_ms, "new_first_ms":new_ms, "legacy_rows":page.items.len(), "new_rows":rows, "legacy_first_window_encoded_bytes":serde_json::to_vec(&page).unwrap().len(), "legacy_paid_peak_bytes":null, "new_paid_reservation_peak_bytes":paid, "legacy_network_requests":0, "new_network_requests":0})
    );
    browser.close();
    let mut refused = Vec::new();
    for keys in [500, 5000] {
        let server = FakeS3::new(keys, false).await;
        let (_settings, _authority, lease, facts) = access(&server.endpoint).await;
        let client = Arc::new(
            crate::remote_discovery::S3DiscoveryClient::from_access_lease(lease.clone()).unwrap(),
        );
        let registry = Arc::new(SelectedWorkspaceRegistry::default());
        let root = registry
            .bind_remote(
                facts,
                "WP7".into(),
                "s3://bucket/".into(),
                client,
                RemoteRecognition::default(),
            )
            .unwrap();
        let old = registry.clone();
        let started = std::time::Instant::now();
        let page =
            tokio::task::spawn_blocking(move || old.list(&root.root_id, None, None, Some(50)))
                .await
                .unwrap()
                .unwrap();
        let old_ms = started.elapsed().as_secs_f64() * 1000.0;
        let old_requests = server.requests.swap(0, Ordering::AcqRel);
        let browser = service();
        let document = browser.document();
        browser.select_root(&document, "root-test").unwrap();
        browser
            .install_s3(&document, "root-test", lease, browser.preparation_version())
            .unwrap();
        let (new_ms, paid, rows, issue) = match first_window(&browser, &document).await {
            Ok((ms, paid, rows)) => (Some(ms), paid, rows, None),
            Err((code, paid)) => {
                refused.push((keys, code));
                (None, paid, 0, Some(code))
            }
        };
        println!(
            "{}",
            serde_json::json!({"source":"S3 loopback", "items":keys, "legacy_first_ms":old_ms, "new_first_ms":new_ms, "new_issue":issue, "legacy_rows":page.items.len(), "new_rows":rows, "legacy_first_window_encoded_bytes":serde_json::to_vec(&page).unwrap().len(), "legacy_paid_peak_bytes":null, "new_paid_reservation_peak_bytes":paid, "legacy_network_requests":old_requests, "new_network_requests":server.requests.load(Ordering::Acquire)})
        );
        browser.close();
    }
    assert!(
        refused.is_empty(),
        "source policies did not admit these comparisons: {refused:?}"
    );
}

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
        if revoke {
            browser.revoke_revision(&facts.connection_revision);
        } else {
            browser.remove_root("root-test");
        }
        // Another owner/control command requires no server progress.
        let peer = service();
        peer.replace_document();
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
    let wire = delegated.wire();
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

#[derive(Clone)]
struct MountedRegistry {
    mount: MountedRootProjection,
    connection: ConnectionProjection,
    acquisitions: Arc<AtomicUsize>,
    revision_override: Arc<Mutex<Option<String>>>,
}
impl BrowserMountAccess for MountedRegistry {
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
        BrowserCommandKind::Observe,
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
    tokio::time::timeout(browser.acquisition_timeout(), async {
        while server.requests.load(Ordering::Acquire) == 0 {
            browser.pump();
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(registry.acquisitions.load(Ordering::Acquire), 0);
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
async fn cr2_recognition_waits_for_capacity_and_never_promotes_passive_interest() {
    let directory = fixture();
    std::fs::write(directory.path().join("a.parquet"), b"PAR1PAR1").unwrap();
    let browser = service();
    let document = local(&browser, directory.path()).await;
    first_window(&browser, &document).await.unwrap();
    tokio::time::timeout(browser.acquisition_timeout(), async {
        while browser.runtime.scheduler.usage().tasks > 0 {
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
    assert!(
        with_engine!(engine, core, core.next_recognition(&document.0, &view))
            .unwrap()
            .is_none()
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
