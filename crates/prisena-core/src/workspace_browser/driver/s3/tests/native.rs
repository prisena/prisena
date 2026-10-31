use super::*;
use crate::application_settings::*;
use crate::connection_registry::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use url::Url;

pub(super) struct AccessFixture {
    _directory: tempfile::TempDir,
    pub registry: Arc<Mutex<ConnectionAuthority>>,
    pub locked: Arc<AtomicBool>,
    pub reads: Arc<AtomicU64>,
    lease: Arc<AccessLease>,
    access_key: Arc<Mutex<String>>,
}

impl AccessFixture {
    pub async fn new(endpoint: Option<Url>, bucket: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let mut settings = match NativeSettings::open(directory.path()).unwrap() {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("fresh settings"),
        };
        let transport = if endpoint.is_some() {
            TransportSecurity::HttpCleartext
        } else {
            TransportSecurity::HttpsSystemTrust
        };
        let endpoint = endpoint.map_or_else(
            || ConnectionEndpoint::AwsRegional {
                region: "us-east-1".into(),
            },
            |url| ConnectionEndpoint::Custom {
                base_url: url.to_string(),
                signing_region: "us-east-1".into(),
                default_bucket_region: "us-east-1".into(),
            },
        );
        settings
            .apply(
                0,
                SettingsMutation::CreateConnection {
                    connection: ConnectionRecord {
                        connection_id: "connection".into(),
                        display_name: "Fake S3".into(),
                        presentation_order: 0,
                        connection_revision: "revision-test".into(),
                        access: ConnectionAccessV1::S3(S3ConnectionAccessV1 {
                            endpoint,
                            addressing: Addressing::PathStyle,
                            transport,
                        }),
                        credential_binding: CredentialBinding {
                            binding_id: "binding".into(),
                            source: CredentialSource::VaultStatic {},
                        },
                        host_key_trust: None,
                        certificate_trust: None,
                    },
                },
            )
            .unwrap();
        settings
            .apply(
                1,
                SettingsMutation::CreateMountedRoot {
                    mounted_root: MountedRootRecord {
                        mount_id: "mount".into(),
                        connection_id: "connection".into(),
                        display_name: "Fake mount".into(),
                        root: MountedRootScopeV1::S3(S3MountedRootV1 {
                            bucket: bucket.into(),
                            prefix: "tables".into(),
                            region_binding: RegionBinding::ConnectionDefault,
                        }),
                    },
                },
            )
            .unwrap();
        let locked = Arc::new(AtomicBool::new(false));
        let reads = Arc::new(AtomicU64::new(0));
        let access_key = Arc::new(Mutex::new("fake-access".to_owned()));
        let read_locked = Arc::clone(&locked);
        let count = Arc::clone(&reads);
        let key = Arc::clone(&access_key);
        let store = NativeCredentialStore::new(
            |_, _| async { Ok(()) },
            move |_| {
                let locked = Arc::clone(&read_locked);
                let count = Arc::clone(&count);
                let key = Arc::clone(&key);
                async move {
                    count.fetch_add(1, Ordering::AcqRel);
                    if locked.load(Ordering::Acquire) {
                        return Err(NativeCredentialStoreError::Locked);
                    }
                    // Synthetic version-2 native vault envelope. No real vault or
                    // sheet is touched; the production serializer stays private.
                    let access = key.lock().unwrap();
                    let mut payload = b"PSKC\x02".to_vec();
                    payload.extend_from_slice(&(access.len() as u32).to_be_bytes());
                    payload.extend_from_slice(&11_u32.to_be_bytes());
                    payload.extend_from_slice(&u32::MAX.to_be_bytes());
                    payload.extend_from_slice(&u64::MAX.to_be_bytes());
                    payload.extend_from_slice(&0_u32.to_be_bytes());
                    payload.extend_from_slice(access.as_bytes());
                    payload.extend_from_slice(b"fake-secret");
                    Ok(NativeCredentialPayload::new(payload).unwrap())
                }
            },
            |_| async { Ok(()) },
        );
        let mut registry = ConnectionAuthority::new_with_native_credential_store(settings, store);
        let lease = Arc::new(
            registry
                .acquire(AccessIntent {
                    connection_id: "connection".into(),
                    connection_revision: "revision-test".into(),
                    target: RegistryDerivedTarget::MountedRoot {
                        mount_id: "mount".into(),
                    },
                })
                .await
                .unwrap(),
        );
        Self {
            _directory: directory,
            registry: Arc::new(Mutex::new(registry)),
            locked,
            reads,
            lease,
            access_key,
        }
    }

    pub fn source(&self, acquisition: BrowserLeaseAcquisition) -> access::AccessLeaseSource {
        self.source_with_connect(acquisition, Duration::from_secs(5))
    }

    fn source_with_connect(
        &self,
        acquisition: BrowserLeaseAcquisition,
        connect_timeout: Duration,
    ) -> access::AccessLeaseSource {
        let registry = Arc::clone(&self.registry);
        access::AccessLeaseSource::new(
            Arc::clone(&self.lease),
            binding(),
            Arc::new(|| Tick(1)),
            Arc::new(move |intent| {
                let resolution = registry.lock().unwrap().begin_reacquire_session(intent);
                Box::pin(async move {
                    let map = |error| match error {
                        ConnectionAuthorityError::CredentialResolutionUnavailable {
                            availability: ConnectionAvailability::Revoked,
                        } => failure(BrowserErrorCode::Revoked),
                        _ => failure(BrowserErrorCode::CredentialUnavailable),
                    };
                    resolution.map_err(map)?.resolve().await.map_err(map)
                })
            }),
            (acquisition != BrowserLeaseAcquisition::FreshPerOperation).then_some(acquisition),
            connect_timeout,
        )
        .unwrap()
    }

    fn driver<T: HttpTransport>(&self, http: T) -> S3Driver<access::AccessLeaseSource, T> {
        self.driver_with_connect(http, Duration::from_secs(5))
    }

    fn driver_with_connect<T: HttpTransport>(
        &self,
        http: T,
        connect_timeout: Duration,
    ) -> S3Driver<access::AccessLeaseSource, T> {
        S3Driver::new(
            self.source_with_connect(BrowserLeaseAcquisition::FreshPerOperation, connect_timeout),
            http,
            directory(),
            policy(),
            Arc::new(|| Tick(1)),
            Arc::new(|bytes| Ok(Box::new(Reserved(bytes)))),
        )
        .unwrap()
    }

    pub(super) fn edit_original(&self) -> String {
        let mut registry = self.registry.lock().unwrap();
        registry
            .apply(ConnectionChangeIntent::ReplaceConnectionAccess {
                expected_document_revision: 2,
                connection_id: "connection".into(),
                expected_connection_revision: "revision-test".into(),
                endpoint: ConnectionEndpoint::AwsRegional {
                    region: "us-west-2".into(),
                },
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpsSystemTrust,
                credential: CredentialChangeIntent::KeepCurrent,
            })
            .unwrap();
        registry.snapshot().connections[0]
            .connection_revision
            .clone()
    }

    pub(super) fn revoke_original(&self) {
        let current = self.edit_original();
        let mut registry = self.registry.lock().unwrap();
        registry.revoke_previous("connection", &current).unwrap();
    }
}

async fn begin<T: HttpTransport>(
    driver: &S3Driver<access::AccessLeaseSource, T>,
    id: u64,
) -> S3Operation<T> {
    let stop = driver.new_stop_handle(OperationId(id));
    let prepared = driver
        .prepare(request(id, driver.lease_acquisition()), stop.clone())
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    driver
        .begin(
            prepared,
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            Arc::new(FakeAuthority::new(Arc::new(AtomicU64::new(1)))),
        )
        .unwrap()
}

#[tokio::test]
async fn actual_lease_driver_rejects_revocation_after_fake_http_dispatch() {
    let fixture = AccessFixture::new(None, "warehouse").await;
    let dispatched = Arc::new(Notify::new());
    let signal = Arc::clone(&dispatched);
    let response = Arc::new(Notify::new());
    let http = FakeHttp {
        answers: Arc::new(Mutex::new(VecDeque::from([Answer {
            hook: Some(Box::new(move || signal.notify_one())),
            pause: Some(Arc::clone(&response)),
            ..Answer::xml(page(&object("tables/a"), None))
        }]))),
        requests: Arc::new(Mutex::new(Vec::new())),
    };
    let driver = fixture.driver(http.clone());
    let mut operation = begin(&driver, 1).await;
    let task = tokio::spawn(async move {
        let step = operation.next(demand()).await;
        (operation, step)
    });
    dispatched.notified().await;
    fixture.revoke_original();
    response.notify_one();
    let (operation, step) = task.await.unwrap();
    assert!(matches!(
        step,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::Revoked,
            ..
        })
    ));
    assert_eq!(http.requests.lock().unwrap().len(), 1);
    assert!(operation.accounting.cost.late_bytes > 0);
    assert_eq!(
        operation
            .finish(FinishReason::Stopped(StopReason::Revoked))
            .await
            .settlement
            .facts
            .resources,
        ResourceSettlement::Released
    );
}

async fn listener() -> (Url, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    (
        format!("http://{}/", listener.local_addr().unwrap())
            .parse()
            .unwrap(),
        listener,
    )
}

async fn read_request(socket: &mut TcpStream) -> Option<String> {
    let mut bytes = Vec::new();
    let mut byte = [0; 1];
    while !bytes.ends_with(b"\r\n\r\n") {
        if socket.read(&mut byte).await.unwrap() == 0 {
            return None;
        }
        assert!(bytes.len() < 16 * 1024, "fixture request header bound");
        bytes.push(byte[0]);
    }
    Some(String::from_utf8(bytes).unwrap())
}

#[tokio::test]
async fn proposed_v1_prepares_and_delivers_a_native_http_window() {
    let resolved = crate::workspace_browser::policy::Policy::resolve(&BrowserPolicy::proposed_v1(
        PolicyEpoch(1),
    ))
    .unwrap();
    let (url, listener) = listener().await;
    let config = S3Policy::from_policy(&resolved, CapabilityEpoch(1)).unwrap();
    let source = FakeSource {
        client: Arc::new(S3DiscoveryClient::for_browser_test(
            url,
            Some("warehouse"),
            "tables/",
            resolved.slice.connect,
        )),
        gates: Arc::new(Gates::default()),
        acquisition: BrowserLeaseAcquisition::FreshPerOperation,
        binding: binding(),
        endpoint: EndpointKind::S3Compatible,
    };
    let driver = S3Driver::new(
        source,
        NativeHttp,
        directory(),
        config,
        Arc::new(|| Tick(1)),
        Arc::new(|bytes| Ok(Box::new(Reserved(bytes)))),
    )
    .unwrap();
    let mut requested = request(1, driver.lease_acquisition());
    (requested.limits, requested.cleanup) = resolved.source_limits(EndpointKind::S3Compatible);
    let stop = driver.new_stop_handle(requested.id);
    let prepared = driver.prepare(requested, stop.clone()).await.unwrap();
    assert!(prepared.request.limits.entries <= resolved.slice.entries);
    assert!(prepared.request.limits.batches <= resolved.slice.batches);

    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        read_request(&mut socket).await.unwrap();
        let body = page(&object("tables/a"), None);
        socket
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
    });
    let mut operation = driver
        .begin(
            prepared.into_operation().unwrap(),
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            Arc::new(FakeAuthority::new(Arc::new(AtomicU64::new(1)))),
        )
        .unwrap();
    let DriverStep::Batch(batch) = operation
        .next(BatchDemand {
            entries: resolved.projection.native_batch.count,
            retained_bytes: resolved.projection.native_batch.bytes,
            backpressure_budget: resolved.calibration.stream_backpressure,
        })
        .await
    else {
        panic!("native window")
    };
    assert_eq!(batch.entries[0].key.name.bytes(), b"a");
    operation.finish(FinishReason::End).await;
    server.await.unwrap();
}

#[tokio::test]
async fn a_list_response_may_take_longer_than_the_connect_budget() {
    let (url, listener) = listener().await;
    let fixture = AccessFixture::new(Some(url), "warehouse").await;
    let driver = fixture.driver_with_connect(NativeHttp, Duration::from_millis(40));
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        read_request(&mut socket).await.unwrap();
        tokio::time::sleep(Duration::from_millis(120)).await;
        let body = page(&object("tables/a"), None);
        let _ = socket
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await;
    });
    let stop = driver.new_stop_handle(OperationId(1));
    let mut requested = request(1, driver.lease_acquisition());
    requested.limits.connect = Duration::from_millis(40);
    requested.limits.wall = Duration::from_secs(2);
    requested.limits.physical_attempts = 1;
    let prepared = driver.prepare(requested, stop.clone()).await.unwrap();
    let mut operation = driver
        .begin(
            prepared.into_operation().unwrap(),
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            Arc::new(FakeAuthority::new(Arc::new(AtomicU64::new(1)))),
        )
        .unwrap();
    let step = operation.next(demand()).await;
    assert!(matches!(step, DriverStep::Batch(_)));
    operation.finish(FinishReason::End).await;
    server.await.unwrap();
}

#[tokio::test]
async fn native_http_tls_establishment_uses_the_connector_timeout() {
    let (mut url, listener) = listener().await;
    url.set_scheme("https").unwrap();
    let release = Arc::new(Notify::new());
    let server_release = Arc::clone(&release);
    let server = tokio::spawn(async move {
        let (_socket, _) = listener.accept().await.unwrap();
        server_release.notified().await;
    });
    let client = S3DiscoveryClient::for_browser_test(
        url,
        Some("warehouse"),
        "tables/",
        Duration::from_millis(40),
    );
    let mut requested = client.browser_list_request(b"", 1, None, None).unwrap();
    *requested.timeout_mut() = Some(Duration::from_secs(1));
    let start = std::time::Instant::now();
    let error = NativeHttp.execute(&client, requested).await.err().unwrap();
    release.notify_one();
    server.await.unwrap();
    assert_eq!(error.code, BrowserErrorCode::EndpointUnavailable);
    assert!(
        start.elapsed() < Duration::from_millis(500),
        "connector deadline, not the 1 s request timeout"
    );
}

#[tokio::test]
async fn prepare_refuses_a_client_with_a_larger_connect_timeout() {
    let fixture = AccessFixture::new(None, "warehouse").await;
    let driver = fixture.driver_with_connect(NativeHttp, Duration::from_millis(100));
    let mut requested = request(1, driver.lease_acquisition());
    requested.limits.connect = Duration::from_millis(40);
    let error = driver
        .prepare(requested, driver.new_stop_handle(OperationId(1)))
        .await
        .err()
        .unwrap();
    assert_eq!(error.operation, OperationId(1));
    assert_eq!(error.binding, Some(binding()));
    assert_eq!(error.failure.code, BrowserErrorCode::Limit);
    assert_eq!(
        error.failure.limiting_axis,
        Some(BrowserLimitReason::Deadline)
    );
}

#[tokio::test]
async fn fresh_generations_reuse_one_http_connection_and_replace_signing_material() {
    let (url, listener) = listener().await;
    let fixture = AccessFixture::new(Some(url), "warehouse").await;
    let driver = fixture.driver(NativeHttp);
    let server = tokio::spawn(async move {
        let done = Arc::new(Notify::new());
        let count = Arc::new(AtomicU64::new(0));
        let received = Arc::new(Mutex::new(Vec::new()));
        let mut connections = 0;
        let mut tasks = tokio::task::JoinSet::new();
        loop {
            tokio::select! {
                _ = done.notified() => break,
                accepted = listener.accept() => {
                    let (mut socket, _) = accepted.unwrap(); connections += 1;
                    let done = Arc::clone(&done); let count = Arc::clone(&count); let received = Arc::clone(&received);
                    tasks.spawn(async move {
                        while let Some(request) = read_request(&mut socket).await {
                            received.lock().unwrap().push(request);
                            let body = page(&object("tables/a"), None);
                            socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
                            if count.fetch_add(1, Ordering::AcqRel) == 1 { done.notify_one(); break; }
                        }
                    });
                }
            }
        }
        tasks.abort_all();
        (connections, received.lock().unwrap().clone())
    });
    let mut first = begin(&driver, 1).await;
    assert!(matches!(first.next(demand()).await, DriverStep::Batch(_)));
    first.finish(FinishReason::End).await;
    *fixture.access_key.lock().unwrap() = "fake-next".into();
    let mut second = begin(&driver, 2).await;
    assert!(matches!(second.next(demand()).await, DriverStep::Batch(_)));
    second.finish(FinishReason::End).await;
    let (connections, requests) = server.await.unwrap();
    assert_eq!(
        connections, 1,
        "credential renewal must retain the Root's pool"
    );
    assert_eq!(requests.len(), 2);
    assert!(requests[0].contains("Credential=fake-access/"));
    assert!(requests[1].contains("Credential=fake-next/"));
    assert_eq!(fixture.reads.load(Ordering::Acquire), 3);
}

#[derive(Default)]
struct Collected(Vec<u8>);
impl BodySink for Collected {
    fn accept(&mut self, bytes: &[u8]) -> Result<(), BrowserFailure> {
        assert!(self.0.len() + bytes.len() <= 8192);
        self.0.extend_from_slice(bytes);
        Ok(())
    }
}

#[tokio::test]
async fn native_http_streams_chunks_before_the_body_is_complete() {
    let (url, listener) = listener().await;
    let release = Arc::new(Notify::new());
    let server_release = Arc::clone(&release);
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        read_request(&mut socket).await.unwrap();
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\none\r\n")
            .await
            .unwrap();
        server_release.notified().await;
        socket.write_all(b"3\r\ntwo\r\n0\r\n\r\n").await.unwrap();
    });
    let client = S3DiscoveryClient::for_test(url, Some("warehouse"), "");
    client.authorize_browser_attempt().unwrap();
    let mut response = NativeHttp
        .execute(
            &client,
            client.browser_list_request(b"", 1, None, None).unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.length, None);
    let mut sink = Collected::default();
    assert!(response.body.read(&mut sink).await.unwrap());
    assert_eq!(sink.0, b"one");
    release.notify_one();
    while response.body.read(&mut sink).await.unwrap() {}
    assert_eq!(sink.0, b"onetwo");
    server.await.unwrap();
}

#[tokio::test]
async fn native_http_content_length_refuses_oversized_body_before_reading_it() {
    let (url, listener) = listener().await;
    let close = Arc::new(Notify::new());
    let server_close = Arc::clone(&close);
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        read_request(&mut socket).await.unwrap();
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1048577\r\n\r\n")
            .await
            .unwrap();
        server_close.notified().await;
    });
    let fixture = AccessFixture::new(Some(url), "warehouse").await;
    let driver = fixture.driver(NativeHttp);
    let mut operation = begin(&driver, 1).await;
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Failed(BrowserFailure {
            limiting_axis: Some(BrowserLimitReason::ProtocolInput),
            ..
        })
    ));
    assert_eq!(operation.accounting.cost.source_bytes, 0);
    close.notify_one();
    server.await.unwrap();
}

#[tokio::test]
async fn native_http_header_and_body_timeouts_are_endpoint_unavailable() {
    for body_timeout in [false, true] {
        let (url, listener) = listener().await;
        let close = Arc::new(Notify::new());
        let server_close = Arc::clone(&close);
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            read_request(&mut socket).await.unwrap();
            if body_timeout {
                socket
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n")
                    .await
                    .unwrap();
            }
            server_close.notified().await;
        });
        let client = S3DiscoveryClient::for_test(url, Some("warehouse"), "");
        client.authorize_browser_attempt().unwrap();
        let mut request = client.browser_list_request(b"", 1, None, None).unwrap();
        *request.timeout_mut() = Some(Duration::from_millis(100));
        let response = NativeHttp.execute(&client, request).await;
        let error = if body_timeout {
            let mut response = response.unwrap();
            assert_eq!(response.length, Some(5));
            response
                .body
                .read(&mut Collected::default())
                .await
                .err()
                .unwrap()
        } else {
            response.err().unwrap()
        };
        assert_eq!(error.code, BrowserErrorCode::EndpointUnavailable);
        close.notify_one();
        server.await.unwrap();
    }
}

#[tokio::test]
async fn directory_suffix_on_a_custom_endpoint_remains_compatible() {
    let fixture = AccessFixture::new(
        Some("http://127.0.0.1:1/".parse().unwrap()),
        "demo--zone--x-s3",
    )
    .await;
    let source = fixture.source(BrowserLeaseAcquisition::FreshPerOperation);
    assert_eq!(source.endpoint(), EndpointKind::S3Compatible);
}
