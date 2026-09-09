use datafusion::arrow::array::Int32Array;
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::parquet::arrow::ArrowWriter;
use datafusion::parquet::basic::Compression;
use datafusion::parquet::file::properties::{WriterProperties, WriterVersion};
use prisena_core::Workbench;
use prisena_core::application_settings::{
    Addressing, ConnectionEndpoint, NativeSettings, RegionBinding, SettingsStartup,
    TransportSecurity,
};
use prisena_core::connection_registry::{
    AccessIntent, ConnectionAuthority, ConnectionChangeIntent, ConnectionMutationOutcome,
    ConnectionMutationTarget, CredentialChangeIntent, CredentialSourceIntent,
    NativeCredentialPayload, NativeCredentialStore, NativeCredentialStoreError,
    NativeStaticCredential, NativeStaticCredentialPresenter, NativeStaticCredentialPromptOutcome,
    RegistryDerivedTarget,
};
use prisena_core::model::OpenBudgetPolicy;
use prisena_core::remote_access::{
    BucketDiscoveryErrorCode, BucketPagingSemantics, ObjectRevisionGuarantee,
    RemoteAccessErrorCode, RemoteDirectoryEntryKind, RemoteReadBudgetPolicy,
    RemoteReadLimitingAxis, RemoteReadOutcome, RemoteReadPurpose, RemoteReadSummaryOperation,
    S3BucketDiscoveryClient, S3ConnectionClient,
};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs::File;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

const OBJECT_BYTES: &[u8] = b"hello-world";
const LAST_MODIFIED: &str = "Wed, 21 Oct 2015 07:28:00 GMT";
const ETAG: &str = "\"fixture-etag\"";

#[derive(Clone)]
struct FixtureBehavior {
    version: Option<&'static str>,
    etag: Option<&'static str>,
    get_identity_override: Option<(Option<&'static str>, Option<&'static str>)>,
    ignore_range: bool,
    redirect_to: Option<String>,
}

#[derive(Clone, Debug)]
struct CapturedRequest {
    method: String,
    target: String,
    headers: BTreeMap<String, String>,
}

struct S3Fixture {
    endpoint: String,
    requests: Arc<Mutex<Vec<CapturedRequest>>>,
    behavior: Arc<Mutex<FixtureBehavior>>,
    response_delay: Arc<Mutex<Duration>>,
    range_response: Arc<Mutex<RangeResponseBehavior>>,
    redirect_status: Arc<AtomicUsize>,
    max_active_requests: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}

#[derive(Clone, Copy, Default)]
enum RangeResponseBehavior {
    #[default]
    Normal,
    ChangedTotalSize,
    ChangedLastModified,
    UnexpectedEncoding,
    OversizedChunked,
    OversizedFixedLength,
    NotFound,
}

struct DiscoveryFixture {
    endpoint: String,
    requests: Arc<Mutex<Vec<CapturedRequest>>>,
    task: JoinHandle<()>,
}

struct RemoteWorkspaceFixture {
    endpoint: String,
    requests: Arc<Mutex<Vec<CapturedRequest>>>,
    object_requests_paused: Arc<AtomicBool>,
    object_requests_seen: Arc<AtomicUsize>,
    object_request_pause_after: Arc<AtomicUsize>,
    object_request_changed: Arc<Notify>,
    task: JoinHandle<()>,
}

impl RemoteWorkspaceFixture {
    async fn spawn(object: Vec<u8>) -> Self {
        Self::spawn_named(object, "demo.parquet").await
    }

    async fn spawn_named(object: Vec<u8>, file_name: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind isolated remote Workspace fixture");
        let address = listener.local_addr().expect("read fixture address");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&requests);
        let object_requests_paused = Arc::new(AtomicBool::new(false));
        let served_object_requests_paused = Arc::clone(&object_requests_paused);
        let object_requests_seen = Arc::new(AtomicUsize::new(0));
        let served_object_requests_seen = Arc::clone(&object_requests_seen);
        let object_request_pause_after = Arc::new(AtomicUsize::new(usize::MAX));
        let served_object_request_pause_after = Arc::clone(&object_request_pause_after);
        let object_request_changed = Arc::new(Notify::new());
        let served_object_request_changed = Arc::clone(&object_request_changed);
        let object = Arc::new(object);
        let listed_key = format!("tables/{file_name}");
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let captured = Arc::clone(&captured);
                let object = Arc::clone(&object);
                let listed_key = listed_key.clone();
                let object_requests_paused = Arc::clone(&served_object_requests_paused);
                let object_requests_seen = Arc::clone(&served_object_requests_seen);
                let object_request_pause_after = Arc::clone(&served_object_request_pause_after);
                let object_request_changed = Arc::clone(&served_object_request_changed);
                tokio::spawn(async move {
                    let request = read_request(&mut stream).await;
                    captured
                        .lock()
                        .expect("remote Workspace fixture request lock")
                        .push(request.clone());
                    if request.target.contains("list-type=2") {
                        let body = list_objects_xml(&[&listed_key], &[], None);
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        stream
                            .write_all(response.as_bytes())
                            .await
                            .expect("write remote Workspace list response");
                        return;
                    }

                    let object_ordinal = object_requests_seen.fetch_add(1, Ordering::AcqRel);
                    if object_ordinal >= object_request_pause_after.load(Ordering::Acquire) {
                        loop {
                            let changed = object_request_changed.notified();
                            tokio::pin!(changed);
                            changed.as_mut().enable();
                            if !object_requests_paused.load(Ordering::Acquire) {
                                break;
                            }
                            changed.await;
                        }
                    }

                    let metadata_headers = format!(
                        "Last-Modified: {LAST_MODIFIED}\r\nContent-Type: application/octet-stream\r\nETag: {ETAG}\r\nx-amz-version-id: workspace-version-1\r\n"
                    );
                    let response = match request.method.as_str() {
                        "HEAD" => format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n{metadata_headers}Connection: close\r\n\r\n",
                            object.len()
                        )
                        .into_bytes(),
                        "GET" => {
                            let range = request
                                .headers
                                .get("range")
                                .and_then(|value| value.strip_prefix("bytes="))
                                .and_then(|value| value.split_once('-'))
                                .and_then(|(start, end)| {
                                    Some(start.parse().ok()?..end.parse().ok()?)
                                })
                                .expect("remote Workspace reads are bounded ranges");
                            partial_response(&object, range, &metadata_headers)
                        }
                        method => panic!("unexpected remote Workspace method {method}"),
                    };
                    let _ = stream.write_all(&response).await;
                });
            }
        });
        Self {
            endpoint: format!("http://{address}"),
            requests,
            object_requests_paused,
            object_requests_seen,
            object_request_pause_after,
            object_request_changed,
            task,
        }
    }

    fn requests(&self) -> Vec<CapturedRequest> {
        self.requests
            .lock()
            .expect("remote Workspace fixture request lock")
            .clone()
    }

    fn pause_object_requests_after(&self, allowed_requests: usize) {
        let pause_after = self
            .object_requests_seen
            .load(Ordering::Acquire)
            .saturating_add(allowed_requests);
        self.object_request_pause_after
            .store(pause_after, Ordering::Release);
        self.object_requests_paused.store(true, Ordering::Release);
    }

    fn release_object_requests(&self) {
        self.object_requests_paused.store(false, Ordering::Release);
        self.object_request_changed.notify_waiters();
    }
}

impl Drop for RemoteWorkspaceFixture {
    fn drop(&mut self) {
        self.release_object_requests();
        self.task.abort();
    }
}

impl DiscoveryFixture {
    async fn spawn(responses: Vec<(u16, String)>) -> Self {
        Self::spawn_with_delay(responses, Duration::ZERO).await
    }

    async fn spawn_with_delay(responses: Vec<(u16, String)>, response_delay: Duration) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind isolated discovery fixture");
        let address = listener.local_addr().expect("read fixture address");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&requests);
        let responses = Arc::new(Mutex::new(VecDeque::from(responses)));
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let request = read_request(&mut stream).await;
                captured
                    .lock()
                    .expect("discovery fixture request lock")
                    .push(request);
                tokio::time::sleep(response_delay).await;
                let (status, body) = responses
                    .lock()
                    .expect("discovery fixture response lock")
                    .pop_front()
                    .expect("one fixture response per request");
                let reason = match status {
                    200 => "OK",
                    403 => "Forbidden",
                    501 => "Not Implemented",
                    _ => "Fixture",
                };
                let response = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream
                    .write_all(response.as_bytes())
                    .await
                    .expect("write discovery fixture response");
            }
        });
        Self {
            endpoint: format!("http://{address}"),
            requests,
            task,
        }
    }

    fn requests(&self) -> Vec<CapturedRequest> {
        self.requests
            .lock()
            .expect("discovery fixture request lock")
            .clone()
    }
}

impl Drop for DiscoveryFixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl S3Fixture {
    async fn spawn(behavior: FixtureBehavior) -> Self {
        Self::spawn_with_bytes(behavior, OBJECT_BYTES.to_vec()).await
    }

    async fn spawn_with_bytes(behavior: FixtureBehavior, object: Vec<u8>) -> Self {
        Self::spawn_with_bytes_and_delay(behavior, object, Duration::ZERO).await
    }

    async fn spawn_with_bytes_and_delay(
        behavior: FixtureBehavior,
        object: Vec<u8>,
        response_delay: Duration,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind isolated S3 fixture");
        let address = listener.local_addr().expect("read fixture address");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&requests);
        let behavior = Arc::new(Mutex::new(behavior));
        let served_behavior = Arc::clone(&behavior);
        let response_delay = Arc::new(Mutex::new(response_delay));
        let served_response_delay = Arc::clone(&response_delay);
        let range_response = Arc::new(Mutex::new(RangeResponseBehavior::Normal));
        let served_range_response = Arc::clone(&range_response);
        let redirect_status = Arc::new(AtomicUsize::new(307));
        let served_redirect_status = Arc::clone(&redirect_status);
        let active_requests = Arc::new(AtomicUsize::new(0));
        let max_active_requests = Arc::new(AtomicUsize::new(0));
        let served_active_requests = Arc::clone(&active_requests);
        let served_max_active_requests = Arc::clone(&max_active_requests);
        let object = Arc::new(object);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let captured = Arc::clone(&captured);
                let behavior = served_behavior
                    .lock()
                    .expect("fixture behavior lock")
                    .clone();
                let response_delay = *served_response_delay
                    .lock()
                    .expect("fixture response-delay lock");
                let range_response = *served_range_response
                    .lock()
                    .expect("fixture range-response lock");
                let redirect_status = served_redirect_status.load(Ordering::Acquire);
                let object = Arc::clone(&object);
                let active_requests = Arc::clone(&served_active_requests);
                let max_active_requests = Arc::clone(&served_max_active_requests);
                tokio::spawn(async move {
                    serve_request(
                        stream,
                        RequestFixtureContext {
                            behavior,
                            object,
                            captured,
                            active_requests,
                            max_active_requests,
                            response_delay,
                            range_response,
                            redirect_status,
                        },
                    )
                    .await;
                });
            }
        });
        Self {
            endpoint: format!("http://{address}"),
            requests,
            behavior,
            response_delay,
            range_response,
            redirect_status,
            max_active_requests,
            task,
        }
    }

    fn requests(&self) -> Vec<CapturedRequest> {
        self.requests.lock().expect("fixture request lock").clone()
    }

    fn replace_behavior(&self, behavior: FixtureBehavior) {
        *self.behavior.lock().expect("fixture behavior lock") = behavior;
    }

    fn replace_response_delay(&self, response_delay: Duration) {
        *self
            .response_delay
            .lock()
            .expect("fixture response-delay lock") = response_delay;
    }

    fn replace_range_response(&self, range_response: RangeResponseBehavior) {
        *self
            .range_response
            .lock()
            .expect("fixture range-response lock") = range_response;
    }

    fn replace_redirect_status(&self, status: usize) {
        self.redirect_status.store(status, Ordering::Release);
    }

    fn max_active_requests(&self) -> usize {
        self.max_active_requests.load(Ordering::Acquire)
    }
}

impl Drop for S3Fixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct RequestFixtureContext {
    behavior: FixtureBehavior,
    object: Arc<Vec<u8>>,
    captured: Arc<Mutex<Vec<CapturedRequest>>>,
    active_requests: Arc<AtomicUsize>,
    max_active_requests: Arc<AtomicUsize>,
    response_delay: Duration,
    range_response: RangeResponseBehavior,
    redirect_status: usize,
}

async fn serve_request(mut stream: TcpStream, context: RequestFixtureContext) {
    let RequestFixtureContext {
        behavior,
        object,
        captured,
        active_requests,
        max_active_requests,
        response_delay,
        range_response,
        redirect_status,
    } = context;
    let request = read_request(&mut stream).await;
    let active = active_requests.fetch_add(1, Ordering::AcqRel) + 1;
    max_active_requests.fetch_max(active, Ordering::AcqRel);
    let _active_request = ActiveRequestGuard(active_requests);
    captured
        .lock()
        .expect("fixture request lock")
        .push(request.clone());
    tokio::time::sleep(response_delay).await;

    if let Some(endpoint) = behavior.redirect_to {
        let response = format!(
            "HTTP/1.1 {redirect_status} Redirect\r\nLocation: {endpoint}{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            request.target
        );
        stream
            .write_all(response.as_bytes())
            .await
            .expect("write fixture redirect");
        return;
    }

    let (version, etag) = if request.method == "GET" {
        behavior
            .get_identity_override
            .unwrap_or((behavior.version, behavior.etag))
    } else {
        (behavior.version, behavior.etag)
    };
    let last_modified = if request.method == "GET"
        && matches!(range_response, RangeResponseBehavior::ChangedLastModified)
    {
        "Thu, 22 Oct 2015 07:28:00 GMT"
    } else {
        LAST_MODIFIED
    };
    let mut metadata_headers =
        format!("Last-Modified: {last_modified}\r\nContent-Type: application/octet-stream\r\n");
    if let Some(etag) = etag {
        metadata_headers.push_str(&format!("ETag: {etag}\r\n"));
    }
    if let Some(version) = version {
        metadata_headers.push_str(&format!("x-amz-version-id: {version}\r\n"));
    }
    if request.method == "GET"
        && matches!(range_response, RangeResponseBehavior::UnexpectedEncoding)
    {
        metadata_headers.push_str("Content-Encoding: gzip\r\n");
    }

    let response = match request.method.as_str() {
        "HEAD" => format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n{metadata_headers}Connection: close\r\n\r\n",
            object.len()
        )
        .into_bytes(),
        "GET" if matches!(range_response, RangeResponseBehavior::NotFound) => {
            let body = "<Error><Code>NoSuchVersion</Code></Error>";
            format!(
                "HTTP/1.1 404 Not Found\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .into_bytes()
        }
        "GET" if behavior.ignore_range => {
            let mut response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n{metadata_headers}Connection: close\r\n\r\n",
                object.len()
            )
            .into_bytes();
            response.extend_from_slice(&object);
            response
        }
        "GET" => {
            let range = request
                .headers
                .get("range")
                .and_then(|value| value.strip_prefix("bytes="))
                .and_then(|value| value.split_once('-'))
                .and_then(|(start, end)| Some(start.parse().ok()?..end.parse().ok()?))
                .expect("guarded reads always send one bounded byte range");
            if matches!(range_response, RangeResponseBehavior::OversizedChunked) {
                oversized_chunked_partial_response(&object, range, &metadata_headers)
            } else if matches!(range_response, RangeResponseBehavior::OversizedFixedLength) {
                oversized_fixed_partial_response(&object, range, &metadata_headers)
            } else if matches!(range_response, RangeResponseBehavior::ChangedTotalSize) {
                partial_response_with_total(&object, range, &metadata_headers, object.len() + 1)
            } else {
                partial_response(&object, range, &metadata_headers)
            }
        }
        method => panic!("unexpected fixture method {method}"),
    };
    stream
        .write_all(&response)
        .await
        .expect("write fixture response");
}

struct ActiveRequestGuard(Arc<AtomicUsize>);

impl Drop for ActiveRequestGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

async fn read_request(stream: &mut TcpStream) -> CapturedRequest {
    let mut bytes = Vec::new();
    let mut buffer = [0_u8; 2048];
    loop {
        let read = stream
            .read(&mut buffer)
            .await
            .expect("read fixture request");
        assert_ne!(read, 0, "request ended before its headers");
        bytes.extend_from_slice(&buffer[..read]);
        if bytes.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        assert!(
            bytes.len() <= 32 * 1024,
            "fixture request headers are bounded"
        );
    }
    let headers = String::from_utf8(bytes).expect("fixture request headers are UTF-8");
    let mut lines = headers.split("\r\n");
    let request_line = lines.next().expect("fixture request line");
    let mut request_parts = request_line.split_whitespace();
    let method = request_parts
        .next()
        .expect("fixture request method")
        .to_owned();
    let target = request_parts
        .next()
        .expect("fixture request target")
        .to_owned();
    let headers = lines
        .take_while(|line| !line.is_empty())
        .map(|line| {
            let (name, value) = line.split_once(':').expect("fixture header syntax");
            (name.to_ascii_lowercase(), value.trim().to_owned())
        })
        .collect();
    CapturedRequest {
        method,
        target,
        headers,
    }
}

fn partial_response(payload: &[u8], range: Range<usize>, metadata_headers: &str) -> Vec<u8> {
    partial_response_with_total(payload, range, metadata_headers, payload.len())
}

fn partial_response_with_total(
    payload: &[u8],
    range: Range<usize>,
    metadata_headers: &str,
    total_size: usize,
) -> Vec<u8> {
    assert!(range.start < range.end);
    assert!(range.end < payload.len());
    let body = &payload[range.start..=range.end];
    let mut response = format!(
        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\n{metadata_headers}Connection: close\r\n\r\n",
        body.len(),
        range.start,
        range.end,
        total_size,
    )
    .into_bytes();
    response.extend_from_slice(body);
    response
}

fn oversized_chunked_partial_response(
    payload: &[u8],
    range: Range<usize>,
    metadata_headers: &str,
) -> Vec<u8> {
    assert!(range.start < range.end);
    assert!(range.end < payload.len());
    let body = &payload[range.start..=range.end];
    let extra = b"not-in-declared-range";
    let mut response = format!(
        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\n{metadata_headers}Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n",
        range.start,
        range.end,
        payload.len(),
        body.len(),
    )
    .into_bytes();
    response.extend_from_slice(body);
    response.extend_from_slice(format!("\r\n{:x}\r\n", extra.len()).as_bytes());
    response.extend_from_slice(extra);
    response.extend_from_slice(b"\r\n0\r\n\r\n");
    response
}

fn oversized_fixed_partial_response(
    payload: &[u8],
    range: Range<usize>,
    metadata_headers: &str,
) -> Vec<u8> {
    assert!(range.start < range.end);
    assert!(range.end < payload.len());
    let selected = &payload[range.start..=range.end];
    let extra = b"not-in-declared-range";
    let content_length = selected.len() + extra.len();
    let mut response = format!(
        "HTTP/1.1 206 Partial Content\r\nContent-Length: {content_length}\r\nContent-Range: bytes {}-{}/{}\r\n{metadata_headers}Connection: close\r\n\r\n",
        range.start,
        range.end,
        payload.len(),
    )
    .into_bytes();
    response.extend_from_slice(selected);
    response.extend_from_slice(extra);
    response
}

fn fake_native_credential_store() -> NativeCredentialStore {
    let values = Arc::new(Mutex::new(HashMap::<String, Vec<u8>>::new()));
    let add_values = Arc::clone(&values);
    let read_values = Arc::clone(&values);
    let delete_values = Arc::clone(&values);
    NativeCredentialStore::new(
        move |binding_id, payload| {
            let values = Arc::clone(&add_values);
            async move {
                values
                    .lock()
                    .expect("fake Keychain lock")
                    .insert(binding_id, payload.as_bytes().to_vec());
                Ok(())
            }
        },
        move |binding_id| {
            let values = Arc::clone(&read_values);
            async move {
                let bytes = values
                    .lock()
                    .expect("fake Keychain lock")
                    .get(&binding_id)
                    .cloned()
                    .ok_or(NativeCredentialStoreError::Missing)?;
                NativeCredentialPayload::new(bytes)
                    .map_err(|_| NativeCredentialStoreError::Misconfigured)
            }
        },
        move |binding_id| {
            let values = Arc::clone(&delete_values);
            async move {
                values
                    .lock()
                    .expect("fake Keychain lock")
                    .remove(&binding_id);
                Ok(())
            }
        },
    )
}

fn submitted_static_credential() -> NativeStaticCredentialPresenter {
    let credential = NativeStaticCredential::new(
        "fixture-access-key".to_owned(),
        "fixture-secret-key".to_owned(),
        Some("fixture-session-token".to_owned()),
    )
    .expect("fixture credential is valid");
    NativeStaticCredentialPresenter::new(move || async move {
        Ok(NativeStaticCredentialPromptOutcome::Submitted(credential))
    })
}

async fn authority_with_mount(
    app_config_directory: &std::path::Path,
    endpoint: &str,
) -> (ConnectionAuthority, String, String, String) {
    let settings = match NativeSettings::open(app_config_directory)
        .expect("open isolated application settings")
    {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("isolated settings must begin at first run"),
    };
    let mut authority = ConnectionAuthority::new_with_native_credential_store(
        settings,
        fake_native_credential_store(),
    );
    let connection = authority
        .apply_with_native_static_handoff(
            ConnectionChangeIntent::CreateConnection {
                expected_document_revision: 0,
                display_name: "Fixture".to_owned(),
                presentation_order: 0,
                endpoint: custom_endpoint(endpoint),
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpCleartext,
                credential_source: CredentialSourceIntent::KeychainStatic,
            },
            submitted_static_credential(),
        )
        .await
        .expect("create fixture Connection");
    let ConnectionMutationOutcome::Applied(connection) = connection else {
        panic!("native credential handoff must complete")
    };
    let ConnectionMutationTarget::Connection {
        connection_id,
        connection_revision,
        ..
    } = connection.target
    else {
        panic!("Connection creation returns its identities")
    };
    let mounted = authority
        .apply(ConnectionChangeIntent::CreateMountedRoot {
            expected_document_revision: 1,
            connection_id: connection_id.clone(),
            display_name: "Tables".to_owned(),
            bucket: "warehouse".to_owned(),
            prefix: "tables".to_owned(),
            region_binding: RegionBinding::ConnectionDefault,
        })
        .expect("create fixture Mounted Root Specification");
    let ConnectionMutationOutcome::Applied(mounted) = mounted else {
        panic!("Mount creation needs no native handoff")
    };
    let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
        panic!("Mount creation returns its identity")
    };
    (authority, connection_id, connection_revision, mount_id)
}

fn custom_endpoint(endpoint: &str) -> ConnectionEndpoint {
    ConnectionEndpoint::Custom {
        base_url: endpoint.to_owned(),
        signing_region: "us-east-1".to_owned(),
        default_bucket_region: "us-east-1".to_owned(),
    }
}

async fn acquire_client(
    authority: &mut ConnectionAuthority,
    connection_id: &str,
    connection_revision: &str,
    mount_id: &str,
) -> S3ConnectionClient {
    let lease = authority
        .acquire(AccessIntent {
            connection_id: connection_id.to_owned(),
            connection_revision: connection_revision.to_owned(),
            target: RegistryDerivedTarget::MountedRoot {
                mount_id: mount_id.to_owned(),
            },
        })
        .await
        .expect("acquire exact fixture capability");
    S3ConnectionClient::from_lease(lease, RemoteReadBudgetPolicy::default())
        .expect("construct one lease-bound S3 client")
}

async fn acquire_discovery_client(
    authority: &mut ConnectionAuthority,
    connection_id: &str,
    connection_revision: &str,
) -> S3BucketDiscoveryClient {
    let lease = authority
        .acquire_bucket_discovery(connection_id, connection_revision)
        .await
        .expect("acquire exact Connection discovery capability");
    S3BucketDiscoveryClient::from_lease(lease, RemoteReadBudgetPolicy::default())
        .expect("construct one Connection-bound discovery client")
}

fn list_buckets_xml(buckets: &[(&str, Option<&str>)], continuation: Option<&str>) -> String {
    let mut xml =
        String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?><ListAllMyBucketsResult><Buckets>");
    for (name, region) in buckets {
        xml.push_str("<Bucket><Name>");
        xml.push_str(name);
        xml.push_str("</Name>");
        if let Some(region) = region {
            xml.push_str("<BucketRegion>");
            xml.push_str(region);
            xml.push_str("</BucketRegion>");
        }
        xml.push_str("</Bucket>");
    }
    xml.push_str("</Buckets>");
    if let Some(continuation) = continuation {
        xml.push_str("<ContinuationToken>");
        xml.push_str(continuation);
        xml.push_str("</ContinuationToken>");
    }
    xml.push_str("</ListAllMyBucketsResult>");
    xml
}

fn list_objects_xml(contents: &[&str], prefixes: &[&str], continuation: Option<&str>) -> String {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?><ListBucketResult>");
    xml.push_str(if continuation.is_some() {
        "<IsTruncated>true</IsTruncated>"
    } else {
        "<IsTruncated>false</IsTruncated>"
    });
    for key in contents {
        xml.push_str("<Contents><Key>");
        xml.push_str(key);
        xml.push_str("</Key></Contents>");
    }
    for prefix in prefixes {
        xml.push_str("<CommonPrefixes><Prefix>");
        xml.push_str(prefix);
        xml.push_str("</Prefix></CommonPrefixes>");
    }
    if let Some(continuation) = continuation {
        xml.push_str("<NextContinuationToken>");
        xml.push_str(continuation);
        xml.push_str("</NextContinuationToken>");
    }
    xml.push_str("</ListBucketResult>");
    xml
}

#[tokio::test]
async fn revision_revocation_drops_in_flight_bucket_discovery() {
    let fixture = DiscoveryFixture::spawn_with_delay(
        vec![(
            200,
            list_buckets_xml(&[("analytics", Some("us-east-1"))], None),
        )],
        Duration::from_secs(2),
    )
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, old_revision, _) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_discovery_client(&mut authority, &connection_id, &old_revision).await;
    let task = tokio::spawn(async move { client.discover_buckets(None, None, 30).await });
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if fixture.requests().len() == 1 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("ListBuckets is in flight before revocation");

    let revised = authority
        .apply(ConnectionChangeIntent::ReplaceConnectionAccess {
            expected_document_revision: 2,
            connection_id: connection_id.clone(),
            expected_connection_revision: old_revision,
            endpoint: ConnectionEndpoint::Custom {
                base_url: fixture.endpoint.clone(),
                signing_region: "us-west-2".to_owned(),
                default_bucket_region: "us-west-2".to_owned(),
            },
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential: CredentialChangeIntent::KeepCurrent,
        })
        .expect("publish a new Connection Revision");
    let ConnectionMutationOutcome::Applied(revised) = revised else {
        panic!("retaining a static binding needs no new handoff")
    };
    let ConnectionMutationTarget::Connection {
        connection_revision: current_revision,
        ..
    } = revised.target
    else {
        panic!("access replacement returns the new Revision")
    };

    let revocation = authority
        .revoke_previous(&connection_id, &current_revision)
        .expect("revoke the Revision owning ListBuckets");
    assert_eq!(revocation.revoked_revision_count, 1);
    let error = tokio::time::timeout(Duration::from_millis(500), task)
        .await
        .expect("revocation wakes ListBuckets without waiting for its response")
        .expect("ListBuckets task joins")
        .expect_err("the revoked discovery cannot publish a page");
    assert_eq!(error.code(), BucketDiscoveryErrorCode::Revoked);
    let summary = error
        .remote_read_summary()
        .expect("revoked discovery keeps its terminal bounded summary");
    assert_eq!(
        summary.operation,
        RemoteReadSummaryOperation::BucketDiscovery
    );
    assert_eq!(summary.outcome, RemoteReadOutcome::Failed);
    assert_eq!(summary.logical_requests, 1);
    assert_eq!(summary.http_attempts, 1);
    assert_eq!(summary.wire_body_bytes, 0);
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn mounted_root_check_uses_one_bounded_head_bucket_ledger() {
    let retry_body = "<Error><Code>SlowDown</Code></Error>".to_owned();
    let fixture = DiscoveryFixture::spawn(vec![
        (429, retry_body.clone()),
        (429, retry_body),
        (200, String::new()),
    ])
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;

    let summary = client
        .mounted_scope()
        .check_mounted_root()
        .await
        .expect("the third bounded HeadBucket attempt succeeds");
    assert_eq!(
        summary.operation,
        RemoteReadSummaryOperation::MountedRootCheck
    );
    assert_eq!(summary.outcome, RemoteReadOutcome::Succeeded);
    assert_eq!(summary.logical_requests, 1);
    assert_eq!(summary.http_attempts, 3);
    assert_eq!(summary.retries, 2);
    assert_eq!(summary.throttling_retries, 2);
    assert_eq!(summary.admitted_source_bytes, 0);
    assert!(summary.wire_body_bytes <= 192 * 1024);

    let requests = fixture.requests();
    assert_eq!(requests.len(), 3);
    for request in requests {
        assert_eq!(request.method, "HEAD");
        assert_eq!(request.target, "/warehouse/");
        assert!(request.headers.contains_key("authorization"));
    }
}

#[tokio::test]
async fn mounted_root_check_failure_carries_only_its_terminal_summary() {
    let fixture = DiscoveryFixture::spawn(vec![(
        403,
        "<Error><Code>AccessDenied</Code></Error>".to_owned(),
    )])
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;

    let error = client
        .mounted_scope()
        .check_mounted_root()
        .await
        .expect_err("HeadBucket permission failure remains typed");
    assert_eq!(error.code(), RemoteAccessErrorCode::PermissionDenied);
    let summary = error
        .remote_read_summary()
        .expect("a dispatched failed Check carries its own summary");
    assert_eq!(
        summary.operation,
        RemoteReadSummaryOperation::MountedRootCheck
    );
    assert_eq!(summary.outcome, RemoteReadOutcome::Failed);
    assert_eq!(summary.logical_requests, 1);
    assert_eq!(summary.http_attempts, 1);
    assert_eq!(summary.retries, 0);
    assert_eq!(summary.admitted_source_bytes, 0);
    assert!(summary.wire_body_bytes <= 64 * 1024);
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn revision_revocation_drops_an_in_flight_mounted_root_check() {
    let fixture = S3Fixture::spawn_with_bytes_and_delay(
        FixtureBehavior {
            version: Some("version-7"),
            etag: Some(ETAG),
            get_identity_override: None,
            ignore_range: false,
            redirect_to: None,
        },
        OBJECT_BYTES.to_vec(),
        Duration::from_secs(2),
    )
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, old_revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &old_revision, &mount_id).await;
    let scope = client.mounted_scope();
    let task = tokio::spawn(async move { scope.check_mounted_root().await });
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if fixture.requests().len() == 1 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("HeadBucket is in flight before revocation");

    let revised = authority
        .apply(ConnectionChangeIntent::ReplaceConnectionAccess {
            expected_document_revision: 2,
            connection_id: connection_id.clone(),
            expected_connection_revision: old_revision,
            endpoint: ConnectionEndpoint::Custom {
                base_url: fixture.endpoint.clone(),
                signing_region: "us-west-2".to_owned(),
                default_bucket_region: "us-west-2".to_owned(),
            },
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential: CredentialChangeIntent::KeepCurrent,
        })
        .expect("publish a new Connection Revision");
    let ConnectionMutationOutcome::Applied(revised) = revised else {
        panic!("retaining a static binding needs no new handoff")
    };
    let ConnectionMutationTarget::Connection {
        connection_revision: current_revision,
        ..
    } = revised.target
    else {
        panic!("access replacement returns the new Revision")
    };

    let revocation = authority
        .revoke_previous(&connection_id, &current_revision)
        .expect("revoke the Revision owning HeadBucket");
    assert_eq!(revocation.revoked_revision_count, 1);
    let error = tokio::time::timeout(Duration::from_millis(500), task)
        .await
        .expect("revocation wakes HeadBucket without waiting for its response")
        .expect("HeadBucket task joins")
        .expect_err("the revoked Check cannot publish success");
    assert_eq!(error.code(), RemoteAccessErrorCode::Revoked);
    let summary = error
        .remote_read_summary()
        .expect("the revoked Check keeps its terminal bounded summary");
    assert_eq!(
        summary.operation,
        RemoteReadSummaryOperation::MountedRootCheck
    );
    assert_eq!(summary.outcome, RemoteReadOutcome::Failed);
    assert_eq!(summary.logical_requests, 1);
    assert_eq!(summary.http_attempts, 1);
    assert_eq!(summary.wire_body_bytes, 0);
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn revision_revocation_drops_an_in_flight_remote_directory_page() {
    let fixture = DiscoveryFixture::spawn_with_delay(
        vec![(200, list_objects_xml(&["tables/demo.parquet"], &[], None))],
        Duration::from_secs(2),
    )
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, old_revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &old_revision, &mount_id).await;
    let scope = client.mounted_scope();
    let task = tokio::spawn(async move { scope.list_directory("", 30).await });
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if fixture.requests().len() == 1 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("ListObjectsV2 is in flight before revocation");

    let revised = authority
        .apply(ConnectionChangeIntent::ReplaceConnectionAccess {
            expected_document_revision: 2,
            connection_id: connection_id.clone(),
            expected_connection_revision: old_revision,
            endpoint: ConnectionEndpoint::Custom {
                base_url: fixture.endpoint.clone(),
                signing_region: "us-west-2".to_owned(),
                default_bucket_region: "us-west-2".to_owned(),
            },
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential: CredentialChangeIntent::KeepCurrent,
        })
        .expect("publish a new Connection Revision");
    let ConnectionMutationOutcome::Applied(revised) = revised else {
        panic!("retaining a static binding needs no new handoff")
    };
    let ConnectionMutationTarget::Connection {
        connection_revision: current_revision,
        ..
    } = revised.target
    else {
        panic!("access replacement returns the new Revision")
    };

    let revocation = authority
        .revoke_previous(&connection_id, &current_revision)
        .expect("revoke the Revision owning ListObjectsV2");
    assert_eq!(revocation.revoked_revision_count, 1);
    let error = tokio::time::timeout(Duration::from_millis(500), task)
        .await
        .expect("revocation wakes ListObjectsV2 without waiting for its response")
        .expect("ListObjectsV2 task joins")
        .expect_err("the revoked directory page cannot publish");
    assert_eq!(error.code(), RemoteAccessErrorCode::Revoked);
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn mounted_scope_lists_all_contained_immediate_structural_entries() {
    const TOKEN: &str = "opaque-object-token-1";
    let fixture = DiscoveryFixture::spawn(vec![
        (
            200,
            list_objects_xml(&["tables/z.parquet"], &["tables/nested/"], Some(TOKEN)),
        ),
        (
            200,
            list_objects_xml(&["tables/a.PQ", "tables/ignored.csv"], &[], None),
        ),
    ])
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;

    let first = client
        .mounted_scope()
        .list_directory("", 2)
        .await
        .expect("list one service page inside the mounted prefix");
    assert_eq!(
        first
            .entries
            .iter()
            .map(|entry| (&entry.kind, entry.relative_path.as_str()))
            .collect::<Vec<_>>(),
        vec![
            (&RemoteDirectoryEntryKind::Directory, "nested"),
            (&RemoteDirectoryEntryKind::File, "z.parquet"),
        ]
    );
    let continuation = first.continuation.expect("service response continues");
    assert!(!format!("{continuation:?}").contains(TOKEN));
    let second = continuation
        .next_page()
        .await
        .expect("consume the native-only continuation");
    assert_eq!(second.entries.len(), 2);
    assert_eq!(second.entries[0].name, "a.PQ");
    assert_eq!(second.entries[0].relative_path, "a.PQ");
    assert_eq!(second.entries[1].name, "ignored.csv");
    assert!(second.continuation.is_none());

    let requests = fixture.requests();
    assert_eq!(requests.len(), 2);
    for request in &requests {
        assert_eq!(request.method, "GET");
        assert!(request.headers.contains_key("authorization"));
        assert!(request.target.starts_with("/warehouse/"));
        assert!(request.target.contains("list-type=2"));
        assert!(request.target.contains("max-keys=2"));
        assert!(request.target.contains("prefix=tables%2F"));
    }
    assert!(!requests[0].target.contains("continuation-token"));
    assert!(
        requests[1]
            .target
            .contains("continuation-token=opaque-object-token-1")
    );
}

#[tokio::test]
async fn mounted_scope_rejects_a_list_objects_token_over_4_kib() {
    let oversized_token = "t".repeat(4 * 1024 + 1);
    let fixture = DiscoveryFixture::spawn(vec![(
        200,
        list_objects_xml(&["tables/one.parquet"], &[], Some(&oversized_token)),
    )])
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;

    let error = client
        .mounted_scope()
        .list_directory("", 100)
        .await
        .expect_err("an oversized ListObjects token is never retained");
    assert_eq!(error.code(), RemoteAccessErrorCode::ProtocolViolation);
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn mounted_scope_allows_the_64_page_list_objects_budget() {
    let responses = (0..33)
        .map(|index| {
            let key = format!("tables/{index:02}.parquet");
            let token = (index < 32).then(|| format!("object-page-{index:02}"));
            (
                200,
                list_objects_xml(&[key.as_str()], &[], token.as_deref()),
            )
        })
        .collect();
    let fixture = DiscoveryFixture::spawn(responses).await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;

    let mut page = client
        .mounted_scope()
        .list_directory("", 1)
        .await
        .expect("start the ListObjects chain");
    let mut item_count = page.entries.len();
    while let Some(cursor) = page.continuation {
        page = cursor
            .next_page()
            .await
            .expect("the first 33 of 64 service pages remain admissible");
        item_count += page.entries.len();
    }
    assert_eq!(item_count, 33);
    assert_eq!(fixture.requests().len(), 33);
}

#[tokio::test]
async fn mounted_scope_rejects_out_of_prefix_service_keys_and_invalid_child_paths() {
    let fixture = DiscoveryFixture::spawn(vec![(
        200,
        list_objects_xml(&["outside/secret.parquet"], &[], None),
    )])
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let scope = client.mounted_scope();

    let error = scope
        .list_directory("", 100)
        .await
        .expect_err("a service key outside the mounted prefix must fail closed");
    assert_eq!(error.code(), RemoteAccessErrorCode::ProtocolViolation);
    let error = scope
        .list_directory("../escape", 100)
        .await
        .expect_err("a caller cannot escape the mounted prefix");
    assert_eq!(error.code(), RemoteAccessErrorCode::InvalidObjectKey);
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn remote_workspace_root_is_lazy_window_local_and_keeps_service_tokens_native() {
    const TOKEN: &str = "workspace-service-token-1";
    let fixture = DiscoveryFixture::spawn(vec![
        (
            200,
            list_objects_xml(&["tables/root.parquet"], &["tables/nested/"], Some(TOKEN)),
        ),
        (200, list_objects_xml(&["tables/second.parquet"], &[], None)),
    ])
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let mounted_root = authority
        .snapshot()
        .mounted_roots
        .into_iter()
        .find(|mounted| mounted.mount_id == mount_id)
        .expect("fixture mount remains committed");
    let lease = authority
        .acquire(AccessIntent {
            connection_id,
            connection_revision: revision,
            target: RegistryDerivedTarget::MountedRoot {
                mount_id: mount_id.clone(),
            },
        })
        .await
        .expect("acquire exact fixture mount capability");
    let prepared = prisena_core::prepare_mounted_workspace_root(mounted_root, lease)
        .expect("prepare a registry-derived remote Workspace Root");
    let workbench = Workbench::default();
    let root = prisena_core::bind_prepared_mounted_workspace_root_if_blank(&workbench, &prepared)
        .await
        .expect("bind a remote Root to one blank Workbench")
        .expect("blank Workbench accepts one Root");
    assert_eq!(
        fixture.requests().len(),
        0,
        "binding performs no remote I/O"
    );
    let root_json = serde_json::to_value(&root).expect("serialize safe Root projection");
    assert_eq!(root_json["kind"], "objectStore");
    assert_eq!(root_json["displayPath"], "s3://warehouse/tables");

    let first =
        prisena_core::list_workspace_entries(&workbench, root.root_id.clone(), None, None, Some(2))
            .await
            .expect("list the remote Root through the ordinary Workspace command");
    let first_json = serde_json::to_value(&first).expect("serialize opaque Workspace page");
    assert_eq!(first_json["items"].as_array().unwrap().len(), 2);
    assert_eq!(first_json["items"][0]["structuralKind"], "directory");
    assert_eq!(first_json["items"][1]["structuralKind"], "file");
    assert_eq!(first_json["items"][0]["recognition"]["status"], "checking");
    assert!(!first_json.to_string().contains(TOKEN));
    let cursor = first_json["nextCursor"]
        .as_str()
        .expect("service continuation becomes a Workspace cursor")
        .to_owned();

    let second =
        prisena_core::list_workspace_entries(&workbench, root.root_id, None, Some(cursor), Some(2))
            .await
            .expect("consume the native Workspace continuation");
    let second_json = serde_json::to_value(&second).expect("serialize second Workspace page");
    assert_eq!(second_json["items"].as_array().unwrap().len(), 1);
    assert_eq!(second_json["items"][0]["name"], "second.parquet");
    assert!(second_json.get("nextCursor").is_none());
    assert_eq!(fixture.requests().len(), 2);
}

#[tokio::test]
async fn remote_workspace_cursor_can_retry_after_a_transient_append_failure() {
    const TOKEN: &str = "workspace-retry-token-1";
    let transient = "<Error><Code>SlowDown</Code></Error>".to_owned();
    let fixture = DiscoveryFixture::spawn(vec![
        (
            200,
            list_objects_xml(&["tables/first.parquet"], &[], Some(TOKEN)),
        ),
        (503, transient.clone()),
        (503, transient.clone()),
        (503, transient),
        (200, list_objects_xml(&["tables/second.parquet"], &[], None)),
    ])
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let mounted_root = authority
        .snapshot()
        .mounted_roots
        .into_iter()
        .find(|mounted| mounted.mount_id == mount_id)
        .expect("fixture mount remains committed");
    let lease = authority
        .acquire(AccessIntent {
            connection_id,
            connection_revision: revision,
            target: RegistryDerivedTarget::MountedRoot {
                mount_id: mount_id.clone(),
            },
        })
        .await
        .expect("acquire exact fixture mount capability");
    let prepared = prisena_core::prepare_mounted_workspace_root(mounted_root, lease)
        .expect("prepare a registry-derived remote Workspace Root");
    let workbench = Workbench::default();
    let root = prisena_core::bind_prepared_mounted_workspace_root_if_blank(&workbench, &prepared)
        .await
        .expect("bind a remote Root")
        .expect("blank Workbench accepts one Root");

    let first =
        prisena_core::list_workspace_entries(&workbench, root.root_id.clone(), None, None, Some(1))
            .await
            .expect("first page should list");
    let first = serde_json::to_value(first).expect("serialize first Workspace page");
    let cursor = first["nextCursor"]
        .as_str()
        .expect("first page should expose an opaque continuation")
        .to_owned();

    let failure = prisena_core::list_workspace_entries(
        &workbench,
        root.root_id.clone(),
        None,
        Some(cursor.clone()),
        Some(1),
    )
    .await
    .expect_err("the exhausted transient service response should fail this append");
    assert!(failure.contains("EndpointUnavailable"), "{failure}");

    let recovered =
        prisena_core::list_workspace_entries(&workbench, root.root_id, None, Some(cursor), Some(1))
            .await
            .expect("the same opaque Cursor should be re-armed for an explicit retry");
    let recovered = serde_json::to_value(recovered).expect("serialize recovered page");
    assert_eq!(recovered["items"][0]["name"], "second.parquet");
    assert!(recovered.get("nextCursor").is_none());
    assert_eq!(fixture.requests().len(), 5);
}

#[tokio::test]
async fn remote_workspace_cursor_rejects_concurrent_reentry_without_losing_the_page() {
    const TOKEN: &str = "workspace-busy-token-1";
    let fixture = DiscoveryFixture::spawn_with_delay(
        vec![
            (
                200,
                list_objects_xml(&["tables/first.parquet"], &[], Some(TOKEN)),
            ),
            (200, list_objects_xml(&["tables/second.parquet"], &[], None)),
        ],
        Duration::from_millis(150),
    )
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let mounted_root = authority
        .snapshot()
        .mounted_roots
        .into_iter()
        .find(|mounted| mounted.mount_id == mount_id)
        .expect("fixture mount remains committed");
    let lease = authority
        .acquire(AccessIntent {
            connection_id,
            connection_revision: revision,
            target: RegistryDerivedTarget::MountedRoot { mount_id },
        })
        .await
        .expect("acquire exact fixture mount capability");
    let prepared = prisena_core::prepare_mounted_workspace_root(mounted_root, lease)
        .expect("prepare a registry-derived remote Workspace Root");
    let workbench = Arc::new(Workbench::default());
    let root = prisena_core::bind_prepared_mounted_workspace_root_if_blank(&workbench, &prepared)
        .await
        .expect("bind a remote Root")
        .expect("blank Workbench accepts one Root");
    let first =
        prisena_core::list_workspace_entries(&workbench, root.root_id.clone(), None, None, Some(1))
            .await
            .expect("first page should list");
    let first = serde_json::to_value(first).expect("serialize first Workspace page");
    let cursor = first["nextCursor"]
        .as_str()
        .expect("first page should expose an opaque continuation")
        .to_owned();

    let first_workbench = Arc::clone(&workbench);
    let first_root_id = root.root_id.clone();
    let first_cursor = cursor.clone();
    let in_flight = tokio::spawn(async move {
        prisena_core::list_workspace_entries(
            &first_workbench,
            first_root_id,
            None,
            Some(first_cursor),
            Some(1),
        )
        .await
    });
    tokio::time::timeout(Duration::from_secs(1), async {
        while fixture.requests().len() < 2 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the first continuation request should reach the fixture");

    let duplicate =
        prisena_core::list_workspace_entries(&workbench, root.root_id, None, Some(cursor), Some(1))
            .await
            .expect_err("one opaque Cursor cannot run two continuations concurrently");
    assert!(duplicate.contains("already in use"), "{duplicate}");

    let page = in_flight
        .await
        .expect("continuation task should join")
        .expect("the admitted continuation should still publish its page");
    let page = serde_json::to_value(page).expect("serialize continuation page");
    assert_eq!(page["items"][0]["name"], "second.parquet");
    assert_eq!(fixture.requests().len(), 2);
}

#[tokio::test]
async fn remote_workspace_root_refresh_is_single_flight_per_directory() {
    let first_page = list_objects_xml(&["tables/first.parquet"], &[], None);
    let fixture = DiscoveryFixture::spawn_with_delay(
        vec![(200, first_page.clone()), (200, first_page)],
        Duration::from_millis(150),
    )
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let mounted_root = authority
        .snapshot()
        .mounted_roots
        .into_iter()
        .find(|mounted| mounted.mount_id == mount_id)
        .expect("fixture mount remains committed");
    let lease = authority
        .acquire(AccessIntent {
            connection_id,
            connection_revision: revision,
            target: RegistryDerivedTarget::MountedRoot { mount_id },
        })
        .await
        .expect("acquire exact fixture mount capability");
    let prepared = prisena_core::prepare_mounted_workspace_root(mounted_root, lease)
        .expect("prepare a registry-derived remote Workspace Root");
    let workbench = Arc::new(Workbench::default());
    let root = prisena_core::bind_prepared_mounted_workspace_root_if_blank(&workbench, &prepared)
        .await
        .expect("bind a remote Root")
        .expect("blank Workbench accepts one Root");

    let first_workbench = Arc::clone(&workbench);
    let first_root_id = root.root_id.clone();
    let in_flight = tokio::spawn(async move {
        prisena_core::list_workspace_entries(&first_workbench, first_root_id, None, None, Some(100))
            .await
    });
    tokio::time::timeout(Duration::from_secs(1), async {
        while fixture.requests().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the first listing should reach the fixture");

    let duplicate =
        prisena_core::list_workspace_entries(&workbench, root.root_id, None, None, Some(100))
            .await
            .expect_err("one directory cannot start a second refresh while the first is in flight");
    assert!(duplicate.contains("already being listed"), "{duplicate}");

    let page = in_flight
        .await
        .expect("first listing task should join")
        .expect("the admitted listing should publish its page");
    let page = serde_json::to_value(page).expect("serialize admitted page");
    assert_eq!(page["items"][0]["name"], "first.parquet");
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn remote_workspace_candidate_opens_and_refocuses_the_exact_guarded_revision() {
    let parquet = std::fs::read(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/prisena-demo.parquet"),
    )
    .expect("read the checked-in Parquet fixture");
    let fixture = RemoteWorkspaceFixture::spawn(parquet).await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let mounted_root = authority
        .snapshot()
        .mounted_roots
        .into_iter()
        .find(|mounted| mounted.mount_id == mount_id)
        .expect("fixture mount remains committed");
    let lease = authority
        .acquire(AccessIntent {
            connection_id: connection_id.clone(),
            connection_revision: revision.clone(),
            target: RegistryDerivedTarget::MountedRoot { mount_id },
        })
        .await
        .expect("acquire exact fixture mount capability");
    let prepared = prisena_core::prepare_mounted_workspace_root(mounted_root, lease)
        .expect("prepare remote Workspace Root");
    let workbench = Workbench::default();
    let root = prisena_core::bind_prepared_mounted_workspace_root_if_blank(&workbench, &prepared)
        .await
        .expect("bind remote Root")
        .expect("blank Workbench accepts remote Root");
    let page = prisena_core::list_workspace_entries(
        &workbench,
        root.root_id.clone(),
        None,
        None,
        Some(100),
    )
    .await
    .expect("discover the remote Parquet candidate");
    let page_json = serde_json::to_value(&page).expect("serialize Workspace page");
    let generation = page_json["generation"].as_u64().expect("page generation");
    prisena_core::recognize_workspace_entries(
        &workbench,
        root.root_id.clone(),
        generation,
        Some(16),
    )
    .await
    .expect("recognize the guarded remote Parquet object");
    let entry_id = page_json["items"][0]["entryId"]
        .as_str()
        .expect("candidate has opaque entry identity")
        .to_owned();

    let open_request_id = "remote-workspace-open-progress".to_owned();
    let prepared_open =
        prisena_core::workspace_root::prepare_workspace_open(&workbench, &root.root_id, &entry_id)
            .await
            .unwrap();
    let request = prisena_core::register_open_request(&workbench, open_request_id.clone()).unwrap();
    request.set_source_name(&prepared_open.source_name());
    let intent = prepared_open.access_intent().unwrap();
    request.admit(&workbench).await.unwrap();
    let fresh_lease = authority.reacquire_session(intent).await.unwrap();
    let opened = prisena_core::workspace_root::open_prepared_workspace_entry(
        &workbench,
        prepared_open,
        prisena_core::workspace_root::WorkspaceActivationMode::FocusOrOpen,
        request,
        Some(fresh_lease),
    )
    .await
    .expect("prepared_open remote activation uses freshly acquired access");
    let opened_json = serde_json::to_value(opened).expect("serialize opened activation");
    assert_eq!(opened_json["kind"], "opened");
    assert_eq!(opened_json["overview"]["targetKind"], "parquetFile");
    assert_eq!(
        opened_json["overview"]["sourcePath"],
        "s3://warehouse/tables/demo.parquet"
    );
    let session_id = opened_json["overview"]["sessionId"]
        .as_str()
        .expect("opened Session identity")
        .to_owned();
    let progress = prisena_core::get_open_attempt(&workbench, open_request_id)
        .await
        .expect("the completed remote Open retains constant-size progress");
    let progress_json = serde_json::to_value(progress).expect("serialize remote Open progress");
    assert_eq!(progress_json["status"], "succeeded");
    assert_eq!(
        progress_json["remoteReadProgress"]["operation"],
        "parquetOpen"
    );
    assert_eq!(progress_json["remoteReadProgress"]["policyVersion"], 2);
    assert_eq!(
        progress_json["remoteReadProgress"]["logicalRequests"]["limit"],
        8_192
    );
    assert_eq!(
        progress_json["remoteReadProgress"]["httpAttempts"]["limit"],
        12_288
    );
    assert_eq!(
        progress_json["remoteReadProgress"]["admittedSourceBytes"]["limit"],
        512_u64 * 1024 * 1024
    );
    assert_eq!(
        progress_json["remoteReadProgress"]["wireBodyBytes"]["limit"],
        768_u64 * 1024 * 1024
    );
    assert_eq!(
        progress_json["remoteReadProgress"]["objectsObserved"]["completed"],
        1
    );
    assert_eq!(
        progress_json["remoteReadProgress"]["objectsObserved"]["limit"],
        2_048
    );
    assert_eq!(
        progress_json["remoteReadProgress"]["listPages"]["limit"],
        64
    );
    assert_eq!(
        progress_json["remoteReadProgress"]["listItems"]["limit"],
        32_768
    );
    assert_eq!(
        progress_json["remoteReadProgress"]["deadlineMillis"],
        60_000
    );
    let serialized_progress = progress_json.to_string();
    assert!(!serialized_progress.contains(&fixture.endpoint));
    assert!(serialized_progress.contains("\"sourceName\":\"demo.parquet\""));
    assert!(!serialized_progress.contains("workspace-version-1"));
    assert!(!serialized_progress.contains(ETAG));

    let focused = prisena_core::activate_workspace_entry(
        &workbench,
        root.root_id,
        entry_id,
        prisena_core::workspace_root::WorkspaceActivationMode::FocusOrOpen,
    )
    .await
    .expect("focus the exact already-open remote object Revision");
    let focused_json = serde_json::to_value(focused).expect("serialize focused activation");
    assert_eq!(focused_json["kind"], "existing");
    assert_eq!(focused_json["sessionIds"][0], session_id);

    let requests = fixture.requests();
    assert!(
        requests.len() >= 5,
        "list, probe, Open ranges, and final witness run"
    );
    assert_eq!(
        requests
            .iter()
            .filter(|request| request.target.contains("list-type=2"))
            .count(),
        1
    );
    for request in requests
        .iter()
        .filter(|request| !request.target.contains("list-type=2"))
    {
        assert!(request.headers.contains_key("authorization"));
    }
    assert!(requests.iter().any(|request| {
        request.method == "GET" && request.target.contains("versionId=workspace-version-1")
    }));

    assert!(prisena_core::close_inspection_session(&workbench, &session_id).await);
    assert!(prisena_core::close_workspace_path(&workbench).await);
    drop(prepared);
    let revised = authority
        .apply(ConnectionChangeIntent::ReplaceConnectionAccess {
            expected_document_revision: 2,
            connection_id: connection_id.clone(),
            expected_connection_revision: revision,
            endpoint: ConnectionEndpoint::Custom {
                base_url: fixture.endpoint.clone(),
                signing_region: "us-west-2".to_owned(),
                default_bucket_region: "us-west-2".to_owned(),
            },
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential: CredentialChangeIntent::KeepCurrent,
        })
        .expect("publish a new Revision after closing the remote Session and Root");
    let ConnectionMutationOutcome::Applied(revised) = revised else {
        panic!("retaining a static binding needs no new handoff")
    };
    let ConnectionMutationTarget::Connection {
        connection_revision: current_revision,
        ..
    } = revised.target
    else {
        panic!("access replacement returns the new Revision")
    };
    let revocation = authority
        .revoke_previous(&connection_id, &current_revision)
        .expect("revoke the closed Session Revision");
    assert_eq!(
        revocation.affected_active_lease_count, 0,
        "the terminal progress handle must not prolong Connection authority"
    );
}

async fn assert_remote_workspace_format(
    object: Vec<u8>,
    file_name: &str,
    candidate_kind: &str,
    target_kind: &str,
) {
    let fixture = RemoteWorkspaceFixture::spawn_named(object, file_name).await;
    let config = tempfile::tempdir().expect("isolated format registry");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let mounted_root = authority
        .snapshot()
        .mounted_roots
        .into_iter()
        .find(|mounted| mounted.mount_id == mount_id)
        .expect("fixture mount");
    let lease = authority
        .acquire(AccessIntent {
            connection_id,
            connection_revision: revision,
            target: RegistryDerivedTarget::MountedRoot { mount_id },
        })
        .await
        .expect("format mount lease");
    let prepared = prisena_core::prepare_mounted_workspace_root(mounted_root, lease)
        .expect("prepared format Root");
    let workbench = Workbench::default();
    let root = prisena_core::bind_prepared_mounted_workspace_root_if_blank(&workbench, &prepared)
        .await
        .expect("bind format Root")
        .expect("blank format Workbench");
    let page = prisena_core::list_workspace_entries(
        &workbench,
        root.root_id.clone(),
        None,
        None,
        Some(100),
    )
    .await
    .expect("list format object");
    let page = serde_json::to_value(page).expect("serialize format page");
    let entry_id = page["items"][0]["entryId"].as_str().unwrap().to_owned();
    let recognized = prisena_core::recognize_workspace_entries(
        &workbench,
        root.root_id.clone(),
        page["generation"].as_u64().unwrap(),
        Some(16),
    )
    .await
    .expect("recognize remote format");
    let recognized = serde_json::to_value(recognized).unwrap();
    assert_eq!(
        recognized["items"][0]["recognition"]["targetKind"],
        candidate_kind
    );
    let opened = prisena_core::activate_workspace_entry_with_typed_error(
        &workbench,
        root.root_id,
        entry_id,
        prisena_core::workspace_root::WorkspaceActivationMode::Fresh,
        Some(format!("open-{candidate_kind}")),
    )
    .await
    .expect("activate remote format");
    let opened = serde_json::to_value(opened).unwrap();
    assert_eq!(opened["overview"]["targetKind"], target_kind);
    assert_eq!(
        opened["overview"]["remoteReadSummary"]["operation"],
        "fileOpen"
    );
}

#[tokio::test]
async fn remote_workspace_recognizes_and_activates_orc_avro_and_csv() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data");
    assert_remote_workspace_format(
        std::fs::read(
            root.join("paimon/orc_append/bucket-0/data-c6910f02-789c-4d3c-98c7-426799cf1fec-0.orc"),
        )
        .unwrap(),
        "sample.orc",
        "orc",
        "orcFile",
    )
    .await;
    assert_remote_workspace_format(
        std::fs::read(
            root.join(
                "paimon/avro_append/bucket-0/data-2e266fb3-7fcd-4f01-82c9-4e8cfeb446a2-0.avro",
            ),
        )
        .unwrap(),
        "sample.avro",
        "avro",
        "avroFile",
    )
    .await;
    assert_remote_workspace_format(
        b"id,name\n1,Ada\n2,\n".to_vec(),
        "sample.csv",
        "csv",
        "csvFile",
    )
    .await;
}

#[tokio::test]
async fn canceling_remote_workspace_open_publishes_no_session_and_allows_a_clean_retry() {
    let parquet = std::fs::read(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/prisena-demo.parquet"),
    )
    .expect("read the checked-in Parquet fixture");
    let fixture = RemoteWorkspaceFixture::spawn(parquet).await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let mounted_root = authority
        .snapshot()
        .mounted_roots
        .into_iter()
        .find(|mounted| mounted.mount_id == mount_id)
        .expect("fixture mount remains committed");
    let lease = authority
        .acquire(AccessIntent {
            connection_id,
            connection_revision: revision,
            target: RegistryDerivedTarget::MountedRoot { mount_id },
        })
        .await
        .expect("acquire exact fixture mount capability");
    let prepared = prisena_core::prepare_mounted_workspace_root(mounted_root, lease)
        .expect("prepare remote Workspace Root");
    let workbench = Arc::new(Workbench::default());
    let root = prisena_core::bind_prepared_mounted_workspace_root_if_blank(&workbench, &prepared)
        .await
        .expect("bind remote Root")
        .expect("blank Workbench accepts remote Root");
    let page = prisena_core::list_workspace_entries(
        &workbench,
        root.root_id.clone(),
        None,
        None,
        Some(100),
    )
    .await
    .expect("discover the remote Parquet candidate");
    let page_json = serde_json::to_value(&page).expect("serialize Workspace page");
    let generation = page_json["generation"].as_u64().expect("page generation");
    prisena_core::recognize_workspace_entries(
        &workbench,
        root.root_id.clone(),
        generation,
        Some(16),
    )
    .await
    .expect("recognize the guarded remote Parquet object");
    let entry_id = page_json["items"][0]["entryId"]
        .as_str()
        .expect("candidate has opaque entry identity")
        .to_owned();

    fixture.pause_object_requests_after(1);
    let requests_before_open = fixture.requests().len();
    let open_request_id = "remote-workspace-open-cancel".to_owned();
    let opening_workbench = Arc::clone(&workbench);
    let opening_root = root.root_id.clone();
    let opening_entry = entry_id.clone();
    let opening_request = open_request_id.clone();
    let opening = tokio::spawn(async move {
        prisena_core::activate_workspace_entry_with_request(
            &opening_workbench,
            opening_root,
            opening_entry,
            prisena_core::workspace_root::WorkspaceActivationMode::FocusOrOpen,
            opening_request,
        )
        .await
    });
    tokio::time::timeout(Duration::from_secs(1), async {
        while fixture.requests().len() < requests_before_open + 2 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the remote Open reaches its paused post-probe object request");

    assert!(
        prisena_core::cancel_open_attempt(&workbench, open_request_id.clone())
            .await
            .expect("cancel command routes to the exact Open attempt")
    );
    let canceled = tokio::time::timeout(Duration::from_secs(1), opening)
        .await
        .expect("remote cancellation drops the pending HTTP future")
        .expect("Open task remains joinable")
        .expect_err("accepted cancellation publishes no activation");
    assert!(canceled.contains("canceled"), "{canceled}");
    let terminal = prisena_core::get_open_attempt(&workbench, open_request_id)
        .await
        .expect("canceled Open retains bounded terminal progress");
    let terminal = serde_json::to_value(terminal).expect("serialize canceled Open progress");
    assert_eq!(terminal["status"], "canceled", "{terminal}");
    assert_eq!(terminal["progress"]["cancelRequested"], true);
    assert_eq!(terminal["remoteReadProgress"]["operation"], "parquetOpen");
    assert!(
        terminal["remoteReadProgress"]["httpAttempts"]["completed"]
            .as_u64()
            .is_some_and(|attempts| attempts >= 1)
    );

    fixture.release_object_requests();
    let retried = prisena_core::activate_workspace_entry(
        &workbench,
        root.root_id,
        entry_id,
        prisena_core::workspace_root::WorkspaceActivationMode::FocusOrOpen,
    )
    .await
    .expect("the same candidate may start a clean Open after cancellation");
    let retried = serde_json::to_value(retried).expect("serialize retried activation");
    assert_eq!(
        retried["kind"], "opened",
        "a canceled attempt must not leave an existing Session"
    );
    let session_id = retried["overview"]["sessionId"]
        .as_str()
        .expect("retried Open publishes one Session");
    assert!(prisena_core::close_inspection_session(&workbench, session_id).await);
}

#[tokio::test]
async fn remote_workspace_open_returns_a_bounded_typed_format_failure() {
    let fixture = RemoteWorkspaceFixture::spawn(b"not a parquet file".to_vec()).await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let mounted_root = authority
        .snapshot()
        .mounted_roots
        .into_iter()
        .find(|mounted| mounted.mount_id == mount_id)
        .expect("fixture mount remains committed");
    let lease = authority
        .acquire(AccessIntent {
            connection_id,
            connection_revision: revision,
            target: RegistryDerivedTarget::MountedRoot { mount_id },
        })
        .await
        .expect("acquire exact fixture mount capability");
    let prepared = prisena_core::prepare_mounted_workspace_root(mounted_root, lease)
        .expect("prepare remote Workspace Root");
    let workbench = Workbench::default();
    let root = prisena_core::bind_prepared_mounted_workspace_root_if_blank(&workbench, &prepared)
        .await
        .expect("bind remote Root")
        .expect("blank Workbench accepts remote Root");
    let page = prisena_core::list_workspace_entries(
        &workbench,
        root.root_id.clone(),
        None,
        None,
        Some(100),
    )
    .await
    .expect("discover the remote candidate");
    let page_json = serde_json::to_value(page).expect("serialize Workspace page");
    let generation = page_json["generation"].as_u64().expect("page generation");
    let entry_id = page_json["items"][0]["entryId"]
        .as_str()
        .expect("candidate has opaque entry identity")
        .to_owned();

    let recognized = prisena_core::recognize_workspace_entries(
        &workbench,
        root.root_id.clone(),
        generation,
        Some(16),
    )
    .await
    .expect("invalid bytes still reach a terminal recognition result");
    let recognized = serde_json::to_value(recognized).expect("serialize recognition result");
    assert_eq!(recognized["items"][0]["recognition"]["status"], "notTarget");

    let failure = prisena_core::activate_workspace_entry_with_typed_error(
        &workbench,
        root.root_id,
        entry_id.clone(),
        prisena_core::workspace_root::WorkspaceActivationMode::Fresh,
        Some("open.invalid-parquet".to_owned()),
    )
    .await
    .expect_err("a non-target remote object cannot start Open");
    let serialized = serde_json::to_value(failure)
        .expect("serialize safe activation rejection")
        .to_string();
    assert!(
        serialized.contains("not an inspectable target"),
        "{serialized}"
    );
    for forbidden in [
        &fixture.endpoint,
        "fixture-access-key",
        "fixture-secret-key",
        ETAG,
        "workspace-version-1",
        "authorization",
    ] {
        assert!(
            !serialized.contains(forbidden),
            "typed remote Open failure leaked transport or revision detail"
        );
    }
}

#[tokio::test]
async fn bucket_discovery_preserves_signed_service_pagination_behind_a_native_cursor() {
    const TOKEN: &str = "opaque-service-token-1";
    let fixture = DiscoveryFixture::spawn(vec![
        (
            200,
            list_buckets_xml(
                &[
                    ("prod-analytics", Some("us-east-1")),
                    ("prod-archive", Some("us-west-2")),
                ],
                Some(TOKEN),
            ),
        ),
        (
            200,
            list_buckets_xml(&[("prod-events", Some("eu-west-1"))], None),
        ),
    ])
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, _) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_discovery_client(&mut authority, &connection_id, &revision).await;

    let first = client
        .discover_buckets(Some("prod-".to_owned()), None, 2)
        .await
        .expect("discover the first signed service page");
    assert_eq!(
        first.page.paging,
        BucketPagingSemantics::ServiceContinuation
    );
    assert!(first.page.has_more);
    assert_eq!(first.page.buckets.len(), 2);
    assert_eq!(first.page.connection_revision, revision);
    let cursor = first
        .continuation
        .expect("service page returns native cursor");
    assert!(!format!("{cursor:?}").contains(TOKEN));
    assert!(!serde_json::to_string(&first.page).unwrap().contains(TOKEN));

    let second = cursor
        .next_page()
        .await
        .expect("consume the opaque service continuation");
    assert_eq!(
        second.page.paging,
        BucketPagingSemantics::ServiceContinuation
    );
    assert!(!second.page.has_more);
    assert_eq!(second.page.buckets[0].name, "prod-events");
    assert!(second.continuation.is_none());

    let requests = fixture.requests();
    assert_eq!(requests.len(), 2);
    for request in &requests {
        assert_eq!(request.method, "GET");
        assert!(request.headers.contains_key("authorization"));
        assert_eq!(
            request
                .headers
                .get("x-amz-security-token")
                .map(String::as_str),
            Some("fixture-session-token")
        );
        assert!(request.target.contains("max-buckets=500"));
        assert!(request.target.contains("prefix=prod-"));
    }
    assert!(!requests[0].target.contains("continuation-token"));
    assert!(
        requests[1]
            .target
            .contains("continuation-token=opaque-service-token-1")
    );
}

#[tokio::test]
async fn bucket_discovery_pages_a_500_item_service_response_before_following_its_token() {
    const TOKEN: &str = "next-service-page";
    let fixture = DiscoveryFixture::spawn(vec![
        (
            200,
            list_buckets_xml(
                &[("prod-c", None), ("prod-a", None), ("prod-b", None)],
                Some(TOKEN),
            ),
        ),
        (200, list_buckets_xml(&[("prod-d", None)], None)),
    ])
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, _) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_discovery_client(&mut authority, &connection_id, &revision).await;

    let first = client
        .discover_buckets(None, None, 2)
        .await
        .expect("project the first local UI page");
    assert_eq!(
        first
            .page
            .buckets
            .iter()
            .map(|bucket| bucket.name.as_str())
            .collect::<Vec<_>>(),
        ["prod-a", "prod-b"]
    );
    assert_eq!(fixture.requests().len(), 1);

    let second = first
        .continuation
        .expect("local projection continues")
        .next_page()
        .await
        .expect("project the remainder of the first service response");
    assert_eq!(second.page.buckets[0].name, "prod-c");
    assert!(second.page.has_more);
    assert_eq!(fixture.requests().len(), 1);

    let third = second
        .continuation
        .expect("service continuation remains native")
        .next_page()
        .await
        .expect("fetch the second service response");
    assert_eq!(third.page.buckets[0].name, "prod-d");
    assert!(!third.page.has_more);
    assert_eq!(fixture.requests().len(), 2);
}

#[tokio::test]
async fn bucket_discovery_bounds_and_locally_pages_a_legacy_compatible_response() {
    let fixture = DiscoveryFixture::spawn(vec![(
        200,
        list_buckets_xml(
            &[
                ("other", None),
                ("prod-c", None),
                ("prod-a", None),
                ("prod-b", None),
                ("prod-d", None),
            ],
            None,
        ),
    )])
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, _) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_discovery_client(&mut authority, &connection_id, &revision).await;

    let first = client
        .discover_buckets(Some("prod-".to_owned()), None, 2)
        .await
        .expect("normalize one legacy all-buckets response");
    let first_summary = first.remote_read_summary.clone();
    assert_eq!(
        first_summary.operation,
        RemoteReadSummaryOperation::BucketDiscovery
    );
    assert_eq!(first_summary.logical_requests, 1);
    assert_eq!(first_summary.http_attempts, 1);
    assert_eq!(first_summary.retries, 0);
    assert_eq!(first_summary.throttling_retries, 0);
    assert_eq!(first_summary.list_pages, 1);
    assert_eq!(first_summary.list_items, 4);
    assert!(first_summary.admitted_source_bytes > 0);
    assert_eq!(
        first_summary.admitted_source_bytes,
        first_summary.wire_body_bytes
    );
    assert_eq!(first.page.paging, BucketPagingSemantics::BoundedSnapshot);
    assert_eq!(
        first
            .page
            .buckets
            .iter()
            .map(|bucket| bucket.name.as_str())
            .collect::<Vec<_>>(),
        vec!["prod-a", "prod-b"]
    );
    let second = first
        .continuation
        .expect("bounded snapshot has a local continuation")
        .next_page()
        .await
        .expect("page the native snapshot without another request");
    assert_eq!(
        second
            .page
            .buckets
            .iter()
            .map(|bucket| bucket.name.as_str())
            .collect::<Vec<_>>(),
        vec!["prod-c", "prod-d"]
    );
    assert!(!second.page.has_more);
    assert_eq!(second.remote_read_summary, first_summary);
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn bucket_discovery_normalizes_permission_and_repeated_token_failures() {
    let denied = DiscoveryFixture::spawn(vec![(
        403,
        "<Error><Code>AccessDenied</Code><Message>secret provider detail</Message></Error>"
            .to_owned(),
    )])
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, _) =
        authority_with_mount(config.path(), &denied.endpoint).await;
    let client = acquire_discovery_client(&mut authority, &connection_id, &revision).await;
    let error = client
        .discover_buckets(None, None, 100)
        .await
        .expect_err("account-wide permission is optional and typed");
    assert_eq!(error.code(), BucketDiscoveryErrorCode::PermissionDenied);
    assert!(!error.to_string().contains("secret provider detail"));

    let repeated = DiscoveryFixture::spawn(vec![
        (200, list_buckets_xml(&[("one", None)], Some("same"))),
        (200, list_buckets_xml(&[("two", None)], Some("same"))),
    ])
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, _) =
        authority_with_mount(config.path(), &repeated.endpoint).await;
    let client = acquire_discovery_client(&mut authority, &connection_id, &revision).await;
    let cursor = client
        .discover_buckets(None, None, 100)
        .await
        .expect("accept the first service token")
        .continuation
        .expect("first response continues");
    let error = cursor
        .next_page()
        .await
        .expect_err("a repeated token must stop the loop");
    assert_eq!(error.code(), BucketDiscoveryErrorCode::InvalidContinuation);
}

#[tokio::test]
async fn bucket_discovery_rejects_a_service_token_over_1024_bytes() {
    let oversized_token = "t".repeat(1_025);
    let fixture = DiscoveryFixture::spawn(vec![(
        200,
        list_buckets_xml(&[("one", None)], Some(&oversized_token)),
    )])
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, _) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_discovery_client(&mut authority, &connection_id, &revision).await;

    let error = client
        .discover_buckets(None, None, 100)
        .await
        .expect_err("an oversized AWS continuation token is never retained");
    assert_eq!(error.code(), BucketDiscoveryErrorCode::InvalidContinuation);
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn bucket_discovery_stops_before_a_twenty_first_service_page() {
    let responses = (0..21)
        .map(|index| {
            let bucket = format!("bucket-{index:02}");
            let token = format!("bucket-page-{index:02}");
            (
                200,
                list_buckets_xml(&[(bucket.as_str(), None)], Some(&token)),
            )
        })
        .collect();
    let fixture = DiscoveryFixture::spawn(responses).await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, _) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_discovery_client(&mut authority, &connection_id, &revision).await;

    let mut result = client
        .discover_buckets(None, None, 500)
        .await
        .expect("start the discovery chain");
    for _ in 1..20 {
        result = result
            .continuation
            .expect("the first twenty service pages continue")
            .next_page()
            .await
            .expect("the first twenty service pages remain admissible");
    }
    assert_eq!(fixture.requests().len(), 20);
    let error = result
        .continuation
        .expect("page twenty exposes the service token")
        .next_page()
        .await
        .expect_err("page twenty-one exceeds the discovery chain");
    assert_eq!(error.code(), BucketDiscoveryErrorCode::LogicalRequestLimit);
    let summary = error
        .remote_read_summary()
        .expect("the rejected UI page retains its exact zero-dispatch ledger");
    assert_eq!(summary.logical_requests, 0);
    assert_eq!(summary.http_attempts, 0);
    assert_eq!(summary.retries, 0);
    assert_eq!(
        summary.limiting_axis,
        Some(RemoteReadLimitingAxis::ListPages)
    );
    assert_eq!(summary.outcome, RemoteReadOutcome::Failed);
    assert_eq!(fixture.requests().len(), 20);
}

#[tokio::test]
async fn bucket_discovery_rejects_xml_nested_deeper_than_32_elements() {
    let mut xml = String::from("<ListAllMyBucketsResult>");
    for _ in 0..32 {
        xml.push_str("<Extension>");
    }
    xml.push_str("<Buckets><Bucket><Name>one</Name></Bucket></Buckets>");
    for _ in 0..32 {
        xml.push_str("</Extension>");
    }
    xml.push_str("</ListAllMyBucketsResult>");
    let fixture = DiscoveryFixture::spawn(vec![(200, xml)]).await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, _) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_discovery_client(&mut authority, &connection_id, &revision).await;

    let error = client
        .discover_buckets(None, None, 100)
        .await
        .expect_err("XML beyond the parser depth bound is terminal");
    assert_eq!(error.code(), BucketDiscoveryErrorCode::InvalidResponse);
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn bucket_discovery_rejects_an_oversized_unknown_xml_text_node() {
    let oversized_extension = "x".repeat(4 * 1024 + 1);
    let body = format!(
        "<ListAllMyBucketsResult><Unknown>{oversized_extension}</Unknown><Buckets><Bucket><Name>valid-bucket</Name></Bucket></Buckets></ListAllMyBucketsResult>"
    );
    let fixture = DiscoveryFixture::spawn(vec![(200, body)]).await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, _) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_discovery_client(&mut authority, &connection_id, &revision).await;

    let error = client
        .discover_buckets(None, None, 100)
        .await
        .expect_err("every XML text node is bounded, including unknown extensions");
    assert_eq!(error.code(), BucketDiscoveryErrorCode::InvalidResponse);
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn bucket_discovery_rejects_multiple_xml_document_roots() {
    let body = concat!(
        "<ListAllMyBucketsResult></ListAllMyBucketsResult>",
        "<ListAllMyBucketsResult></ListAllMyBucketsResult>"
    )
    .to_owned();
    let fixture = DiscoveryFixture::spawn(vec![(200, body)]).await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, _) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_discovery_client(&mut authority, &connection_id, &revision).await;

    let error = client
        .discover_buckets(None, None, 100)
        .await
        .expect_err("ListBuckets must be one well-formed XML document");
    assert_eq!(error.code(), BucketDiscoveryErrorCode::InvalidResponse);
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn bucket_discovery_rejects_more_than_200_000_xml_events() {
    let mut xml = String::from("<ListAllMyBucketsResult>");
    for _ in 0..200_000 {
        xml.push_str("<Extension/>");
    }
    xml.push_str("</ListAllMyBucketsResult>");
    let fixture = DiscoveryFixture::spawn(vec![(200, xml)]).await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, _) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_discovery_client(&mut authority, &connection_id, &revision).await;

    let error = client
        .discover_buckets(None, None, 100)
        .await
        .expect_err("an excessive XML event stream is terminal");
    assert_eq!(error.code(), BucketDiscoveryErrorCode::InvalidResponse);
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn bucket_discovery_reports_candidate_overflow_as_a_list_item_limit() {
    let names = (0..10_001)
        .map(|index| format!("bucket-{index:05}"))
        .collect::<Vec<_>>();
    let candidates = names
        .iter()
        .map(|name| (name.as_str(), None))
        .collect::<Vec<_>>();
    let fixture = DiscoveryFixture::spawn(vec![(200, list_buckets_xml(&candidates, None))]).await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, _) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_discovery_client(&mut authority, &connection_id, &revision).await;

    let error = client
        .discover_buckets(None, None, 500)
        .await
        .expect_err("the 10,001st candidate exceeds the discovery-chain item bound");
    assert_eq!(error.code(), BucketDiscoveryErrorCode::ResponseTooLarge);
    let summary = error
        .remote_read_summary()
        .expect("candidate overflow keeps its bounded terminal summary");
    assert!(!summary.byte_limited);
    assert_eq!(
        summary.limiting_axis,
        Some(RemoteReadLimitingAxis::ListItems)
    );
    assert_eq!(summary.list_items, 10_001);
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn bucket_discovery_rejects_a_candidate_name_over_255_bytes() {
    let oversized_name = "b".repeat(256);
    let fixture = DiscoveryFixture::spawn(vec![(
        200,
        list_buckets_xml(&[(oversized_name.as_str(), None)], None),
    )])
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, _) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_discovery_client(&mut authority, &connection_id, &revision).await;

    let error = client
        .discover_buckets(None, None, 100)
        .await
        .expect_err("oversized bucket names are not selectable candidates");
    assert_eq!(error.code(), BucketDiscoveryErrorCode::InvalidResponse);
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn version_qualified_ranges_are_signed_scoped_and_identity_guarded() {
    let fixture = S3Fixture::spawn(FixtureBehavior {
        version: Some("version-7"),
        etag: Some(ETAG),
        get_identity_override: None,
        ignore_range: false,
        redirect_to: None,
    })
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let scope = client.mounted_scope();
    let operation = scope.begin_read(RemoteReadPurpose::ParquetOpen);

    let object = operation
        .observe("demo.parquet")
        .await
        .expect("observe one in-prefix object revision");
    assert_eq!(object.len(), OBJECT_BYTES.len() as u64);
    assert_eq!(
        object.revision_guarantee(),
        ObjectRevisionGuarantee::VersionQualified
    );
    let bytes = operation
        .read_range(&object, 1..5)
        .await
        .expect("read one exact guarded range");
    assert_eq!(bytes.as_ref(), b"ello");

    let requests = fixture.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        (requests[0].method.as_str(), requests[0].target.as_str()),
        ("HEAD", "/warehouse/tables/demo.parquet")
    );
    assert_eq!(requests[1].method, "GET");
    assert_eq!(
        requests[1].target,
        "/warehouse/tables/demo.parquet?versionId=version-7"
    );
    assert_eq!(
        requests[1].headers.get("range").map(String::as_str),
        Some("bytes=0-10")
    );
    assert_eq!(
        requests[1]
            .headers
            .get("accept-encoding")
            .map(String::as_str),
        Some("identity")
    );
    assert!(
        requests[1]
            .headers
            .get("authorization")
            .is_some_and(|value| value.starts_with("AWS4-HMAC-SHA256 ")),
        "the exact Connection credential provider must sign the request"
    );
    assert_eq!(
        operation.budget_snapshot(),
        prisena_core::remote_access::RemoteReadBudgetSnapshot {
            purpose: RemoteReadPurpose::ParquetOpen,
            logical_requests: 2,
            attempts: 2,
            source_bytes: 11,
            wire_bytes: 11,
            unique_objects: 1,
            cache_hit_requests: 0,
            cache_hit_bytes: 0,
            cache_miss_requests: 1,
            cache_joins: 0,
            cache_insertions: 1,
            cache_evictions: 0,
            cache_bypasses: 0,
        }
    );
    let summary = operation.successful_summary();
    assert_eq!(summary.throttling_retries, 0);
    assert_eq!(summary.list_pages, 0);
    assert_eq!(summary.list_items, 0);
    assert_eq!(summary.coalescing_overread_bytes, 7);
    assert_eq!(summary.discarded_late_body_bytes, 0);
    assert_eq!(summary.limiting_axis, None);

    let cached = object.begin_read(RemoteReadPurpose::LiveRead);
    assert_eq!(
        cached
            .read_range(&object, 2..4)
            .await
            .expect("a later operation may use the validated revision cache")
            .as_ref(),
        b"ll"
    );
    assert_eq!(
        fixture.requests().len(),
        2,
        "an authorized cache hit dispatches no duplicate GET"
    );
    let cached_budget = cached.budget_snapshot();
    assert_eq!(cached_budget.logical_requests, 1);
    assert_eq!(cached_budget.attempts, 0);
    assert_eq!(cached_budget.cache_hit_requests, 1);
    assert_eq!(cached_budget.cache_hit_bytes, OBJECT_BYTES.len() as u64);
}

#[tokio::test]
async fn final_remote_client_release_purges_revision_cache_across_capability_kinds() {
    let fixture = S3Fixture::spawn(FixtureBehavior {
        version: Some("version-final-lease"),
        etag: Some(ETAG),
        get_identity_override: None,
        ignore_range: false,
        redirect_to: None,
    })
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let discovery = acquire_discovery_client(&mut authority, &connection_id, &revision).await;
    let operation = client
        .mounted_scope()
        .begin_read(RemoteReadPurpose::LiveRead);
    let object = operation
        .observe("last-lease.parquet")
        .await
        .expect("observe the first exact object Revision");
    operation
        .read_range(&object, 1..5)
        .await
        .expect("populate the Revision cache");

    drop(object);
    drop(operation);
    drop(client);
    drop(discovery);

    let reacquired = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let operation = reacquired
        .mounted_scope()
        .begin_read(RemoteReadPurpose::LiveRead);
    let object = operation
        .observe("last-lease.parquet")
        .await
        .expect("re-observe the same exact object Revision");
    operation
        .read_range(&object, 1..5)
        .await
        .expect("read after the old capability lifetime ended");

    let requests = fixture.requests();
    assert_eq!(
        requests
            .iter()
            .filter(|request| request.method == "GET")
            .count(),
        2,
        "the old Revision cache must not survive its final remote client"
    );
}

#[tokio::test]
async fn absent_or_null_versions_use_if_match_without_an_unguarded_fallback() {
    for version in [None, Some("null")] {
        let fixture = S3Fixture::spawn(FixtureBehavior {
            version,
            etag: Some(ETAG),
            get_identity_override: None,
            ignore_range: false,
            redirect_to: None,
        })
        .await;
        let config = tempfile::tempdir().expect("create isolated app config directory");
        let (mut authority, connection_id, revision, mount_id) =
            authority_with_mount(config.path(), &fixture.endpoint).await;
        let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
        let operation = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen);
        let object = operation
            .observe("demo.parquet")
            .await
            .expect("strong ETag is an admissible fallback tier");
        assert_eq!(
            object.revision_guarantee(),
            ObjectRevisionGuarantee::EtagConditioned
        );
        operation
            .read_range(&object, 0..5)
            .await
            .expect("ETag-conditioned range succeeds");
        operation
            .validate_current_revision(&object)
            .await
            .expect("the final ETag-conditioned HEAD succeeds");

        let requests = fixture.requests();
        assert_eq!(requests.len(), 3);
        assert_eq!(
            requests[1].headers.get("if-match").map(String::as_str),
            Some(ETAG)
        );
        assert!(!requests[1].target.contains("versionId="));
        assert_eq!(requests[2].method, "HEAD");
        assert_eq!(
            requests[2].headers.get("if-match").map(String::as_str),
            Some(ETAG)
        );
        assert!(!requests[2].target.contains("versionId="));
    }
}

#[tokio::test]
async fn missing_exact_version_is_distinct_from_a_missing_etag_conditioned_object() {
    for (version, expected_guarantee, expected_error) in [
        (
            Some("version-7"),
            ObjectRevisionGuarantee::VersionQualified,
            RemoteAccessErrorCode::ObjectVersionUnavailable,
        ),
        (
            Some("null"),
            ObjectRevisionGuarantee::EtagConditioned,
            RemoteAccessErrorCode::ObjectNotFound,
        ),
    ] {
        let fixture = S3Fixture::spawn(FixtureBehavior {
            version,
            etag: Some(ETAG),
            get_identity_override: None,
            ignore_range: false,
            redirect_to: None,
        })
        .await;
        let config = tempfile::tempdir().expect("create isolated app config directory");
        let (mut authority, connection_id, revision, mount_id) =
            authority_with_mount(config.path(), &fixture.endpoint).await;
        let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
        let object = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen)
            .observe("missing-bound-object.parquet")
            .await
            .expect("bind the object before it becomes unavailable");
        assert_eq!(object.revision_guarantee(), expected_guarantee);
        fixture.replace_range_response(RangeResponseBehavior::NotFound);

        let error = object
            .begin_read(RemoteReadPurpose::LiveRead)
            .read_range(&object, 0..1)
            .await
            .expect_err("the bound object no longer resolves");
        assert_eq!(error.code(), expected_error, "version marker: {version:?}");
    }
}

#[tokio::test]
async fn exact_concurrent_cache_misses_share_one_guarded_fetch() {
    let fixture = S3Fixture::spawn_with_bytes_and_delay(
        FixtureBehavior {
            version: Some("version-7"),
            etag: Some(ETAG),
            get_identity_override: None,
            ignore_range: false,
            redirect_to: None,
        },
        OBJECT_BYTES.to_vec(),
        Duration::from_millis(50),
    )
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let open = client
        .mounted_scope()
        .begin_read(RemoteReadPurpose::ParquetOpen);
    let object = open
        .observe("single-flight.parquet")
        .await
        .expect("observe exact object Revision");
    let first = object.begin_read(RemoteReadPurpose::LiveRead);
    let second = object.begin_read(RemoteReadPurpose::LiveRead);

    let (first_bytes, second_bytes) = tokio::join!(
        first.read_range(&object, 1..5),
        second.read_range(&object, 2..6)
    );
    assert_eq!(
        first_bytes.expect("leader or joiner read").as_ref(),
        b"ello"
    );
    assert_eq!(
        second_bytes.expect("leader or joiner read").as_ref(),
        b"llo-"
    );
    assert_eq!(
        fixture.requests().len(),
        2,
        "one HEAD and one shared guarded GET are sufficient"
    );
    let first = first.budget_snapshot();
    let second = second.budget_snapshot();
    assert_eq!(first.cache_miss_requests + second.cache_miss_requests, 1);
    assert_eq!(first.cache_joins + second.cache_joins, 1);
    assert_eq!(first.attempts + second.attempts, 1);
    assert_eq!(first.source_bytes, OBJECT_BYTES.len() as u64);
    assert_eq!(second.source_bytes, OBJECT_BYTES.len() as u64);
}

#[tokio::test]
async fn stable_connection_scheduling_is_shared_across_live_revisions() {
    let fixture = S3Fixture::spawn_with_bytes_and_delay(
        FixtureBehavior {
            version: Some("version-7"),
            etag: Some(ETAG),
            get_identity_override: None,
            ignore_range: false,
            redirect_to: None,
        },
        OBJECT_BYTES.to_vec(),
        Duration::from_millis(250),
    )
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, old_revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let old_client = acquire_client(&mut authority, &connection_id, &old_revision, &mount_id).await;
    let revised = authority
        .apply(ConnectionChangeIntent::ReplaceConnectionAccess {
            expected_document_revision: 2,
            connection_id: connection_id.clone(),
            expected_connection_revision: old_revision,
            endpoint: ConnectionEndpoint::Custom {
                base_url: fixture.endpoint.clone(),
                signing_region: "us-west-2".to_owned(),
                default_bucket_region: "us-west-2".to_owned(),
            },
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential: CredentialChangeIntent::KeepCurrent,
        })
        .expect("publish a second live Connection Revision");
    let ConnectionMutationOutcome::Applied(revised) = revised else {
        panic!("retaining a static binding needs no new handoff")
    };
    let ConnectionMutationTarget::Connection {
        connection_revision: new_revision,
        ..
    } = revised.target
    else {
        panic!("access replacement returns the new Revision")
    };
    let new_client = acquire_client(&mut authority, &connection_id, &new_revision, &mount_id).await;

    let mut requests = tokio::task::JoinSet::new();
    for index in 0..9 {
        let client = if index % 2 == 0 {
            old_client.clone()
        } else {
            new_client.clone()
        };
        requests.spawn(async move {
            client
                .mounted_scope()
                .begin_read(RemoteReadPurpose::LiveRead)
                .observe(&format!("parallel-{index}.parquet"))
                .await
        });
    }
    while let Some(result) = requests.join_next().await {
        result
            .expect("parallel observation task remains joinable")
            .expect("parallel observation succeeds");
    }

    assert_eq!(fixture.requests().len(), 9);
    assert!(
        fixture.max_active_requests() <= 8,
        "old and new Revisions exceeded the stable Connection's 8-attempt ceiling: {}",
        fixture.max_active_requests()
    );
}

#[tokio::test]
async fn canceling_the_only_cache_waiter_aborts_the_flight_without_cache_admission() {
    let fixture = S3Fixture::spawn_with_bytes_and_delay(
        FixtureBehavior {
            version: Some("version-7"),
            etag: Some(ETAG),
            get_identity_override: None,
            ignore_range: false,
            redirect_to: None,
        },
        OBJECT_BYTES.to_vec(),
        Duration::from_millis(250),
    )
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let open = client
        .mounted_scope()
        .begin_read(RemoteReadPurpose::ParquetOpen);
    let object = open
        .observe("cancel-flight.parquet")
        .await
        .expect("observe exact object Revision");
    let canceled = object.begin_read(RemoteReadPurpose::LiveRead);
    let canceled_object = object.clone();
    let canceled_task =
        tokio::spawn(async move { canceled.read_range(&canceled_object, 1..5).await });
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if fixture.requests().len() >= 2 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the canceled waiter dispatches its guarded GET");
    canceled_task.abort();
    let _ = canceled_task.await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    let retry = object.begin_read(RemoteReadPurpose::LiveRead);
    assert_eq!(
        retry
            .read_range(&object, 1..5)
            .await
            .expect("a later caller starts a fresh guarded flight")
            .as_ref(),
        b"ello"
    );
    assert_eq!(
        fixture.requests().len(),
        3,
        "one HEAD, the canceled GET, and one fresh GET are required"
    );
}

#[tokio::test]
async fn canceling_one_cache_waiter_preserves_a_flight_owned_by_another_waiter() {
    let fixture = S3Fixture::spawn_with_bytes_and_delay(
        FixtureBehavior {
            version: Some("version-7"),
            etag: Some(ETAG),
            get_identity_override: None,
            ignore_range: false,
            redirect_to: None,
        },
        OBJECT_BYTES.to_vec(),
        Duration::from_millis(250),
    )
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let open = client
        .mounted_scope()
        .begin_read(RemoteReadPurpose::ParquetOpen);
    let object = open
        .observe("shared-cancel-flight.parquet")
        .await
        .expect("observe exact object Revision");

    let leader = object.begin_read(RemoteReadPurpose::LiveRead);
    let leader_object = object.clone();
    let leader_task = tokio::spawn(async move { leader.read_range(&leader_object, 1..5).await });
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if fixture.requests().len() >= 2 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the leader dispatches its guarded GET");

    let joiner = object.begin_read(RemoteReadPurpose::LiveRead);
    let joiner_task_operation = joiner.clone();
    let joiner_object = object.clone();
    let joiner_task =
        tokio::spawn(async move { joiner_task_operation.read_range(&joiner_object, 2..6).await });
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if joiner.budget_snapshot().cache_joins == 1 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the second operation joins the exact in-flight range");
    leader_task.abort();
    let _ = leader_task.await;

    assert_eq!(
        joiner_task
            .await
            .expect("joiner task remains alive")
            .expect("remaining waiter receives the guarded range")
            .as_ref(),
        b"llo-"
    );
    assert_eq!(
        fixture.requests().len(),
        2,
        "one HEAD and one shared guarded GET remain sufficient"
    );
}

#[tokio::test]
async fn observation_without_a_version_or_etag_fails_closed() {
    let fixture = S3Fixture::spawn(FixtureBehavior {
        version: None,
        etag: None,
        get_identity_override: None,
        ignore_range: false,
        redirect_to: None,
    })
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let operation = client
        .mounted_scope()
        .begin_read(RemoteReadPurpose::ParquetOpen);

    let error = operation
        .observe("demo.parquet")
        .await
        .expect_err("a weak observation must publish no bound object");
    assert_eq!(
        error.code(),
        RemoteAccessErrorCode::RevisionGuardUnavailable
    );
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn ignored_range_responses_are_rejected_instead_of_staged_in_full() {
    let fixture = S3Fixture::spawn(FixtureBehavior {
        version: Some("version-7"),
        etag: Some(ETAG),
        get_identity_override: None,
        ignore_range: true,
        redirect_to: None,
    })
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let operation = client
        .mounted_scope()
        .begin_read(RemoteReadPurpose::ParquetOpen);
    let object = operation
        .observe("demo.parquet")
        .await
        .expect("observe strong revision");

    let error = operation
        .read_range(&object, 1..5)
        .await
        .expect_err("a 200 response to Range must fail closed");
    assert_eq!(error.code(), RemoteAccessErrorCode::RangeUnsupported);
    assert_eq!(fixture.requests().len(), 2);
}

#[tokio::test]
async fn an_encoded_range_response_is_rejected_before_its_body_is_admitted() {
    let fixture = S3Fixture::spawn(FixtureBehavior {
        version: Some("version-7"),
        etag: Some(ETAG),
        get_identity_override: None,
        ignore_range: false,
        redirect_to: None,
    })
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let operation = client
        .mounted_scope()
        .begin_read(RemoteReadPurpose::ParquetOpen);
    let object = operation
        .observe("encoded-range.parquet")
        .await
        .expect("observe strong revision");
    fixture.replace_range_response(RangeResponseBehavior::UnexpectedEncoding);

    let error = operation
        .read_range(&object, 1..5)
        .await
        .expect_err("Content-Encoding other than identity must fail closed");
    assert_eq!(error.code(), RemoteAccessErrorCode::RangeUnsupported);
    let budget = operation.budget_snapshot();
    assert_eq!(budget.source_bytes, 0);
    assert_eq!(budget.wire_bytes, 0);
    assert_eq!(
        fixture.requests().len(),
        2,
        "protocol failure never retries"
    );
}

#[tokio::test]
async fn a_chunked_range_without_content_length_fails_before_body_staging() {
    let fixture = S3Fixture::spawn(FixtureBehavior {
        version: Some("version-7"),
        etag: Some(ETAG),
        get_identity_override: None,
        ignore_range: false,
        redirect_to: None,
    })
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let operation = client
        .mounted_scope()
        .begin_read(RemoteReadPurpose::ParquetOpen);
    let object = operation
        .observe("oversized-chunked-range.parquet")
        .await
        .expect("observe strong revision");
    fixture.replace_range_response(RangeResponseBehavior::OversizedChunked);

    let error = operation
        .read_range(&object, 1..5)
        .await
        .expect_err("bytes beyond the exact Content-Range must fail closed");
    assert_eq!(error.code(), RemoteAccessErrorCode::RangeUnsupported);
    let budget = operation.budget_snapshot();
    assert_eq!(budget.source_bytes, 0);
    assert_eq!(
        budget.wire_bytes, 0,
        "the invalid headers reject body admission"
    );
    assert_eq!(
        fixture.requests().len(),
        2,
        "protocol failure never retries"
    );
}

#[tokio::test]
async fn a_content_length_larger_than_content_range_fails_before_body_staging() {
    let fixture = S3Fixture::spawn(FixtureBehavior {
        version: Some("version-7"),
        etag: Some(ETAG),
        get_identity_override: None,
        ignore_range: false,
        redirect_to: None,
    })
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let operation = client
        .mounted_scope()
        .begin_read(RemoteReadPurpose::ParquetOpen);
    let object = operation
        .observe("oversized-fixed-range.parquet")
        .await
        .expect("observe strong revision");
    fixture.replace_range_response(RangeResponseBehavior::OversizedFixedLength);

    let error = operation
        .read_range(&object, 1..5)
        .await
        .expect_err("inconsistent range headers must fail closed");
    assert_eq!(error.code(), RemoteAccessErrorCode::RangeUnsupported);
    let budget = operation.budget_snapshot();
    assert_eq!(budget.source_bytes, 0);
    assert_eq!(
        budget.wire_bytes, 0,
        "inconsistent headers reject body admission"
    );
    assert_eq!(
        fixture.requests().len(),
        2,
        "protocol failure never retries"
    );
}

#[tokio::test]
async fn a_range_with_changed_response_identity_is_never_admitted() {
    let fixture = S3Fixture::spawn(FixtureBehavior {
        version: Some("version-7"),
        etag: Some(ETAG),
        get_identity_override: Some((Some("version-8"), Some(ETAG))),
        ignore_range: false,
        redirect_to: None,
    })
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let operation = client
        .mounted_scope()
        .begin_read(RemoteReadPurpose::ParquetOpen);
    let object = operation
        .observe("demo.parquet")
        .await
        .expect("bind version 7");

    let error = operation
        .read_range(&object, 0..5)
        .await
        .expect_err("a response claiming version 8 cannot satisfy version 7");
    assert_eq!(error.code(), RemoteAccessErrorCode::ObjectChanged);
    assert_eq!(fixture.requests().len(), 2);
}

#[tokio::test]
async fn a_range_with_omitted_response_identity_is_guard_unsupported() {
    for (version, get_identity_override) in [
        (Some("version-7"), (None, Some(ETAG))),
        (Some("null"), (Some("null"), None)),
    ] {
        let fixture = S3Fixture::spawn(FixtureBehavior {
            version,
            etag: Some(ETAG),
            get_identity_override: Some(get_identity_override),
            ignore_range: false,
            redirect_to: None,
        })
        .await;
        let config = tempfile::tempdir().expect("create isolated app config directory");
        let (mut authority, connection_id, revision, mount_id) =
            authority_with_mount(config.path(), &fixture.endpoint).await;
        let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
        let operation = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen);
        let object = operation
            .observe("omitted-response-identity.parquet")
            .await
            .expect("bind the initial complete object Revision");

        let error = operation
            .read_range(&object, 0..5)
            .await
            .expect_err("a later range must repeat its required response identity");
        assert_eq!(
            error.code(),
            RemoteAccessErrorCode::RevisionGuardUnsupported
        );
        assert_eq!(fixture.requests().len(), 2);
    }

    let fixture = S3Fixture::spawn(FixtureBehavior {
        version: Some("version-7"),
        etag: Some(ETAG),
        get_identity_override: None,
        ignore_range: false,
        redirect_to: None,
    })
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let operation = client
        .mounted_scope()
        .begin_read(RemoteReadPurpose::ParquetOpen);
    let object = operation
        .observe("omitted-final-witness.parquet")
        .await
        .expect("bind the complete initial object Revision");
    fixture.replace_behavior(FixtureBehavior {
        version: None,
        etag: None,
        get_identity_override: None,
        ignore_range: false,
        redirect_to: None,
    });
    let error = operation
        .validate_current_revision(&object)
        .await
        .expect_err("the final witness must repeat the bound response identity");
    assert_eq!(
        error.code(),
        RemoteAccessErrorCode::RevisionGuardUnsupported
    );
}

#[tokio::test]
async fn an_etag_match_does_not_admit_changed_size_or_last_modified() {
    for behavior in [
        RangeResponseBehavior::ChangedTotalSize,
        RangeResponseBehavior::ChangedLastModified,
    ] {
        let fixture = S3Fixture::spawn(FixtureBehavior {
            version: Some("null"),
            etag: Some(ETAG),
            get_identity_override: None,
            ignore_range: false,
            redirect_to: None,
        })
        .await;
        let config = tempfile::tempdir().expect("create isolated app config directory");
        let (mut authority, connection_id, revision, mount_id) =
            authority_with_mount(config.path(), &fixture.endpoint).await;
        let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
        let operation = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen);
        let object = operation
            .observe("same-etag-changed-metadata.parquet")
            .await
            .expect("bind the ETag-conditioned object Revision");
        assert_eq!(
            object.revision_guarantee(),
            ObjectRevisionGuarantee::EtagConditioned
        );
        fixture.replace_range_response(behavior);

        let error = operation
            .read_range(&object, 0..5)
            .await
            .expect_err("matching ETag alone cannot admit changed object metadata");
        assert_eq!(error.code(), RemoteAccessErrorCode::ObjectChanged);
        assert_eq!(
            fixture.requests().len(),
            2,
            "revision mismatch is terminal and never retries"
        );
    }
}

#[tokio::test]
async fn traversal_is_rejected_before_any_remote_dispatch() {
    let fixture = S3Fixture::spawn(FixtureBehavior {
        version: Some("version-7"),
        etag: Some(ETAG),
        get_identity_override: None,
        ignore_range: false,
        redirect_to: None,
    })
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let operation = client
        .mounted_scope()
        .begin_read(RemoteReadPurpose::ParquetOpen);

    let error = operation
        .observe("../escape.parquet")
        .await
        .expect_err("relative traversal must never reach S3");
    assert_eq!(error.code(), RemoteAccessErrorCode::InvalidObjectKey);
    assert!(fixture.requests().is_empty());
}

#[tokio::test]
async fn explicit_revision_revocation_blocks_later_ranges_before_dispatch() {
    let fixture = S3Fixture::spawn(FixtureBehavior {
        version: Some("version-7"),
        etag: Some(ETAG),
        get_identity_override: None,
        ignore_range: false,
        redirect_to: None,
    })
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, old_revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &old_revision, &mount_id).await;
    let operation = client
        .mounted_scope()
        .begin_read(RemoteReadPurpose::ParquetOpen);
    let object = operation
        .observe("demo.parquet")
        .await
        .expect("observe before revocation");
    operation
        .read_range(&object, 0..5)
        .await
        .expect("populate one validated cache block before revocation");

    let revised = authority
        .apply(ConnectionChangeIntent::ReplaceConnectionAccess {
            expected_document_revision: 2,
            connection_id: connection_id.clone(),
            expected_connection_revision: old_revision.clone(),
            endpoint: ConnectionEndpoint::Custom {
                base_url: fixture.endpoint.clone(),
                signing_region: "us-west-2".to_owned(),
                default_bucket_region: "us-west-2".to_owned(),
            },
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential: CredentialChangeIntent::KeepCurrent,
        })
        .expect("publish a new Connection Revision");
    let ConnectionMutationOutcome::Applied(revised) = revised else {
        panic!("retaining a static binding needs no new handoff")
    };
    let ConnectionMutationTarget::Connection {
        connection_revision: current_revision,
        ..
    } = revised.target
    else {
        panic!("access replacement returns the new Revision")
    };
    assert_ne!(current_revision, old_revision);
    let revocation = authority
        .revoke_previous(&connection_id, &current_revision)
        .expect("explicitly revoke the old capability");
    assert_eq!(revocation.revoked_revision_count, 1);
    assert_eq!(revocation.affected_active_lease_count, 1);

    let error = operation
        .read_range(&object, 0..5)
        .await
        .expect_err("revoked capability cannot dispatch another range");
    assert_eq!(error.code(), RemoteAccessErrorCode::Revoked);
    assert_eq!(
        fixture.requests().len(),
        2,
        "revocation is checked before a cached block can be returned"
    );
}

#[tokio::test]
async fn revision_revocation_drops_an_in_flight_range_without_waiting_for_the_response() {
    let fixture = S3Fixture::spawn(FixtureBehavior {
        version: Some("version-7"),
        etag: Some(ETAG),
        get_identity_override: None,
        ignore_range: false,
        redirect_to: None,
    })
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, old_revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &old_revision, &mount_id).await;
    let open = client
        .mounted_scope()
        .begin_read(RemoteReadPurpose::ParquetOpen);
    let object = open
        .observe("in-flight-revocation.parquet")
        .await
        .expect("observe before delaying the guarded range");
    fixture.replace_response_delay(Duration::from_secs(2));

    let in_flight = object.begin_read(RemoteReadPurpose::LiveRead);
    let in_flight_object = object.clone();
    let task = tokio::spawn(async move { in_flight.read_range(&in_flight_object, 0..5).await });
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if fixture.requests().len() >= 2 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the guarded range is in flight before revocation");

    let revised = authority
        .apply(ConnectionChangeIntent::ReplaceConnectionAccess {
            expected_document_revision: 2,
            connection_id: connection_id.clone(),
            expected_connection_revision: old_revision,
            endpoint: ConnectionEndpoint::Custom {
                base_url: fixture.endpoint.clone(),
                signing_region: "us-west-2".to_owned(),
                default_bucket_region: "us-west-2".to_owned(),
            },
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential: CredentialChangeIntent::KeepCurrent,
        })
        .expect("publish a new Connection Revision");
    let ConnectionMutationOutcome::Applied(revised) = revised else {
        panic!("retaining a static binding needs no new handoff")
    };
    let ConnectionMutationTarget::Connection {
        connection_revision: current_revision,
        ..
    } = revised.target
    else {
        panic!("access replacement returns the new Revision")
    };

    let revoked_at = tokio::time::Instant::now();
    let revocation = authority
        .revoke_previous(&connection_id, &current_revision)
        .expect("revoke the Revision owning the active request");
    assert_eq!(revocation.revoked_revision_count, 1);
    let error = tokio::time::timeout(Duration::from_millis(500), task)
        .await
        .expect("revocation wakes the request without waiting for the two-second response")
        .expect("range task joins")
        .expect_err("an in-flight request cannot complete after revocation");
    assert_eq!(error.code(), RemoteAccessErrorCode::Revoked);
    assert!(revoked_at.elapsed() < Duration::from_millis(500));
    assert_eq!(
        fixture.requests().len(),
        2,
        "revocation performs no follow-up I/O"
    );
}

#[tokio::test]
async fn redirects_are_rejected_without_forwarding_the_signed_request() {
    for status in [301, 302, 307, 308] {
        for same_host in [true, false] {
            let redirect_target = S3Fixture::spawn(FixtureBehavior {
                version: Some("version-7"),
                etag: Some(ETAG),
                get_identity_override: None,
                ignore_range: false,
                redirect_to: None,
            })
            .await;
            let redirect_source = S3Fixture::spawn(FixtureBehavior {
                version: None,
                etag: None,
                get_identity_override: None,
                ignore_range: false,
                redirect_to: None,
            })
            .await;
            let destination = if same_host {
                redirect_source.endpoint.clone()
            } else {
                redirect_target.endpoint.clone()
            };
            redirect_source.replace_behavior(FixtureBehavior {
                version: None,
                etag: None,
                get_identity_override: None,
                ignore_range: false,
                redirect_to: Some(destination),
            });
            redirect_source.replace_redirect_status(status);
            let config = tempfile::tempdir().expect("create isolated app config directory");
            let (mut authority, connection_id, revision, mount_id) =
                authority_with_mount(config.path(), &redirect_source.endpoint).await;
            let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
            let operation = client
                .mounted_scope()
                .begin_read(RemoteReadPurpose::ParquetOpen);

            let error = operation
                .observe("demo.parquet")
                .await
                .expect_err("a signed request must never follow a redirect");
            assert_eq!(
                error.code(),
                RemoteAccessErrorCode::RedirectRejected,
                "status={status}, same_host={same_host}"
            );
            assert_eq!(
                redirect_source.requests().len(),
                1,
                "status={status}, same_host={same_host}"
            );
            assert!(
                redirect_target.requests().is_empty(),
                "the redirect target must receive neither credentials nor object identity: status={status}, same_host={same_host}"
            );
        }
    }
}

#[tokio::test]
async fn a_real_parquet_structure_snapshot_is_loaded_only_through_guarded_ranges() {
    let parquet_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/prisena-demo.parquet");
    let parquet_bytes = std::fs::read(&parquet_path).expect("read checked-in Parquet fixture");
    let fixture = S3Fixture::spawn_with_bytes(
        FixtureBehavior {
            version: Some("version-7"),
            etag: Some(ETAG),
            get_identity_override: None,
            ignore_range: false,
            redirect_to: None,
        },
        parquet_bytes.clone(),
    )
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let operation = client
        .mounted_scope()
        .begin_read(RemoteReadPurpose::ParquetOpen);
    let object = operation
        .observe("prisena-demo.parquet")
        .await
        .expect("bind the fixture object Revision");

    let (subject, overview) = operation
        .inspect_parquet(&object, 90, &OpenBudgetPolicy::default().parquet)
        .await
        .expect("load a complete retained structure through guarded random reads");

    assert_eq!(overview.source_name, "prisena-demo.parquet");
    assert_eq!(
        overview.source_path,
        "s3://warehouse/tables/prisena-demo.parquet"
    );
    assert!(overview.source_revision.starts_with("remote-revision-"));
    assert_eq!(overview.file_size, parquet_bytes.len() as u64);
    assert!(overview.footer_bytes > 8);
    assert!(overview.row_group_count > 0);
    assert!(!overview.schema.is_empty());
    let counts = subject.structure_counts();
    assert_eq!(counts.row_groups, overview.row_group_count);
    assert!(counts.column_chunks > 0);
    assert!(counts.pages > 0);
    let pages = prisena_parquet::get_parquet_pages(&subject, 0, 0, 0, 500)
        .expect("retained Page inventory is source-I/O-free");
    assert!(
        serde_json::to_value(pages).unwrap()["total"]
            .as_u64()
            .unwrap_or_default()
            > 0
    );
    assert!(
        overview.warnings[0].contains("complete admitted"),
        "the remote Open must state that its structure arena is complete"
    );

    let requests = fixture.requests();
    assert!(
        requests.len() >= 3,
        "initial/final HEAD plus structure ranges are expected"
    );
    assert_eq!(requests[0].method, "HEAD");
    assert_eq!(requests.last().unwrap().method, "HEAD");
    assert!(
        requests
            .last()
            .unwrap()
            .target
            .contains("versionId=version-7"),
        "the final Open witness must address the exact observed Version ID"
    );
    for request in &requests[1..requests.len() - 1] {
        assert_eq!(request.method, "GET");
        assert!(request.headers.contains_key("range"));
        assert!(request.target.contains("versionId=version-7"));
    }
    let budget = operation.budget_snapshot();
    assert_eq!(budget.attempts as usize, requests.len());
    assert_eq!(budget.unique_objects, 1);
    assert!(budget.cache_hit_requests > 0);
    assert_eq!(budget.cache_miss_requests, 1);
    assert_eq!(budget.wire_bytes, parquet_bytes.len() as u64);
    assert!(budget.source_bytes >= budget.wire_bytes);
}

#[tokio::test]
async fn a_one_hundred_thousand_page_remote_open_fits_the_frozen_request_envelope() {
    const PAGE_COUNT: usize = 100_000;

    let fixture_directory = tempfile::tempdir().expect("create measured fixture directory");
    let parquet_path = fixture_directory.path().join("many-pages.parquet");
    let schema = Arc::new(Schema::new(vec![Field::new(
        "value",
        DataType::Int32,
        false,
    )]));
    let values = Int32Array::from_iter_values(0..i32::try_from(PAGE_COUNT).unwrap());
    let batch = RecordBatch::try_new(Arc::clone(&schema), vec![Arc::new(values)])
        .expect("many-Page fixture batch should be valid");
    let properties = WriterProperties::builder()
        .set_writer_version(WriterVersion::PARQUET_2_0)
        .set_compression(Compression::UNCOMPRESSED)
        .set_dictionary_enabled(false)
        .set_data_page_row_count_limit(1)
        .set_write_batch_size(1)
        .set_max_row_group_row_count(Some(PAGE_COUNT))
        .build();
    let file = File::create(&parquet_path).expect("create measured many-Page fixture");
    let mut writer = ArrowWriter::try_new(file, schema, Some(properties))
        .expect("open measured many-Page writer");
    writer
        .write(&batch)
        .expect("write measured many-Page fixture");
    writer.close().expect("close measured many-Page fixture");
    let parquet_bytes = std::fs::read(&parquet_path).expect("read measured many-Page fixture");

    let fixture = S3Fixture::spawn_with_bytes(
        FixtureBehavior {
            version: Some("many-page-version"),
            etag: Some(ETAG),
            get_identity_override: None,
            ignore_range: false,
            redirect_to: None,
        },
        parquet_bytes,
    )
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let client = acquire_client(&mut authority, &connection_id, &revision, &mount_id).await;
    let operation = client
        .mounted_scope()
        .begin_read(RemoteReadPurpose::ParquetOpen);
    let object = operation
        .observe("many-pages.parquet")
        .await
        .expect("bind the measured fixture Object Revision");

    let (subject, _) = operation
        .inspect_parquet(&object, 91, &OpenBudgetPolicy::default().parquet)
        .await
        .expect("the measured many-Page remote Open should fit its frozen envelope");

    assert_eq!(subject.structure_counts().pages, PAGE_COUNT);
    let summary = operation.successful_summary();
    assert!(
        summary.logical_requests <= 256,
        "block scanning should leave ample room below the 8,192-request Open limit: {summary:?}"
    );
    assert_eq!(summary.limiting_axis, None);
    assert!(!summary.byte_limited);
    let requests = fixture.requests();
    assert_eq!(
        requests.first().map(|request| request.method.as_str()),
        Some("HEAD")
    );
    assert_eq!(
        requests.last().map(|request| request.method.as_str()),
        Some("HEAD")
    );
    assert!(
        requests
            .iter()
            .filter(|request| request.method == "GET")
            .count()
            <= 256,
        "the actual transport must not regress to one GET per physical Page"
    );
}

#[tokio::test]
async fn a_complete_remote_parquet_open_publishes_one_existing_session_shape() {
    let parquet_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/prisena-demo.parquet");
    let parquet_bytes = std::fs::read(parquet_path).expect("read checked-in Parquet fixture");
    let fixture = S3Fixture::spawn_with_bytes(
        FixtureBehavior {
            version: Some("version-7"),
            etag: Some(ETAG),
            get_identity_override: None,
            ignore_range: false,
            redirect_to: None,
        },
        parquet_bytes,
    )
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let lease = authority
        .acquire(AccessIntent {
            connection_id: connection_id.clone(),
            connection_revision: revision.clone(),
            target: RegistryDerivedTarget::MountedRoot { mount_id },
        })
        .await
        .expect("acquire exact mounted-root capability");
    let workbench = prisena_core::Workbench::default();

    let overview = prisena_core::open_remote_parquet_file(
        &workbench,
        lease,
        "prisena-demo.parquet".to_owned(),
    )
    .await
    .expect("publish a remote Parquet Session through the existing seam");
    let session_id = overview.session_id().to_owned();
    assert_eq!(
        overview.source_path(),
        "s3://warehouse/tables/prisena-demo.parquet"
    );
    let overview_json =
        serde_json::to_value(&overview).expect("serialize safe remote Session evidence");
    assert_eq!(
        overview_json["sourceAccess"]["kind"], "remote",
        "{overview_json}"
    );
    assert_eq!(overview_json["sourceAccess"]["connectionId"], connection_id);
    assert_eq!(overview_json["sourceAccess"]["connectionName"], "Fixture");
    assert_eq!(
        overview_json["sourceAccess"]["connectionRevision"],
        revision
    );
    assert_eq!(overview_json["sourceAccess"]["transport"], "httpCleartext");
    assert_eq!(
        overview_json["sourceAccess"]["guardStrength"],
        "versionQualified"
    );
    let revision_fingerprint = overview_json["sourceAccess"]["revisionFingerprint"]
        .as_str()
        .expect("remote Session projects one bounded Revision fingerprint");
    let fingerprint = revision_fingerprint
        .strip_prefix("version·")
        .expect("the fingerprint labels its Version-qualified source");
    assert_eq!(fingerprint.len(), 12);
    assert!(fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(overview_json["sourceAccess"]["httpWarning"], true);
    assert_eq!(
        overview_json["sourceAccess"]["targetRevisionId"],
        overview.source_revision()
    );
    assert_eq!(overview_json["remoteReadSummary"]["policyVersion"], 2);
    assert_eq!(
        overview_json["remoteReadSummary"]["operation"],
        "parquetOpen"
    );
    assert_eq!(overview_json["remoteReadSummary"]["outcome"], "succeeded");
    assert!(
        overview_json["remoteReadSummary"]["logicalRequests"]
            .as_u64()
            .is_some_and(|count| count > 0)
    );
    let serialized_overview = overview_json.to_string();
    for forbidden in [
        &fixture.endpoint,
        "fixture-access-key",
        "fixture-secret-key",
        ETAG,
        "version-7",
        "authorization",
    ] {
        assert!(
            !serialized_overview.contains(forbidden),
            "safe Session evidence leaked a transport or credential marker"
        );
    }

    let groups = prisena_core::get_row_groups(&workbench, session_id.clone(), None, 0, 500)
        .await
        .expect("retained remote Row Groups use the existing command");
    assert!(
        serde_json::to_value(groups).unwrap()["total"]
            .as_u64()
            .unwrap()
            > 0
    );
    let pages = prisena_core::get_parquet_pages(&workbench, session_id.clone(), None, 0, 0, 0, 500)
        .await
        .expect("retained remote Pages use the existing command");
    assert!(
        serde_json::to_value(pages).unwrap()["total"]
            .as_u64()
            .unwrap()
            > 0
    );
    let preview = prisena_core::preview_parquet_data(
        &workbench,
        session_id.clone(),
        None,
        prisena_core::parquet_inspection::ParquetPreviewScope::File,
        0,
        5,
    )
    .await
    .expect("remote Preview uses the same Session command and guarded live ranges");
    let preview = serde_json::to_value(preview).expect("serialize remote Preview evidence");
    assert_eq!(preview["rows"].as_array().map(Vec::len), Some(5));
    assert_eq!(preview["remoteReadSummary"]["policyVersion"], 2);
    assert_eq!(preview["remoteReadSummary"]["operation"], "liveRead");
    assert_eq!(preview["remoteReadSummary"]["outcome"], "succeeded");
    assert!(
        preview["remoteReadSummary"]["logicalRequests"]
            .as_u64()
            .is_some_and(|count| count > 0)
    );
    let detail =
        prisena_core::get_parquet_page_detail(&workbench, session_id.clone(), None, 0, 0, 0)
            .await
            .expect("remote Page Detail uses guarded ranges from the retained ordinal");
    let detail = serde_json::to_value(detail).expect("serialize remote Page Detail evidence");
    assert_eq!(detail["evidenceOrigin"], "native");
    assert_eq!(detail["remoteReadSummary"]["policyVersion"], 2);
    assert_eq!(detail["remoteReadSummary"]["operation"], "liveRead");
    assert_eq!(detail["remoteReadSummary"]["outcome"], "succeeded");
    for evidence in [&preview, &detail] {
        let serialized = evidence.to_string();
        for forbidden in [
            &fixture.endpoint,
            "fixture-access-key",
            "fixture-secret-key",
            ETAG,
            "version-7",
            "authorization",
        ] {
            assert!(
                !serialized.contains(forbidden),
                "safe Live Read evidence leaked a transport or credential marker"
            );
        }
    }
    let requests_before_query = fixture.requests().len();
    let query = prisena_core::run_query(
        &workbench,
        &session_id,
        "SELECT trip_id FROM data".to_owned(),
        7,
    )
    .await
    .expect("remote Query uses the existing Run command and guarded readers");
    let query = serde_json::to_value(query).expect("serialize remote Query result");
    assert_eq!(query["status"], "completed");
    assert_eq!(query["totalRows"], 6_000);
    assert_eq!(query["rows"].as_array().map(Vec::len), Some(7));
    assert_eq!(
        query["targetBinding"]["sourceAccess"],
        overview_json["sourceAccess"]
    );
    assert_eq!(query["remoteReadSummary"]["policyVersion"], 2);
    assert_eq!(query["remoteReadSummary"]["operation"], "query");
    assert_eq!(query["remoteReadSummary"]["outcome"], "succeeded");
    let serialized_query = query.to_string();
    for forbidden in [
        &fixture.endpoint,
        "fixture-access-key",
        "fixture-secret-key",
        ETAG,
        "version-7",
        "authorization",
    ] {
        assert!(
            !serialized_query.contains(forbidden),
            "safe Run evidence leaked a transport or credential marker"
        );
    }
    let requests = fixture.requests();
    let query_requests = &requests[requests_before_query..];
    assert!(
        !query_requests.is_empty(),
        "Query must finish with a guarded revision witness even if every range is cached"
    );
    assert_eq!(query_requests.last().unwrap().method, "HEAD");
    assert!(
        query_requests
            .last()
            .unwrap()
            .target
            .contains("versionId=version-7"),
        "the final Query witness must address the Session's exact Version ID"
    );
    for request in &query_requests[..query_requests.len() - 1] {
        assert_eq!(request.method, "GET");
        assert!(request.headers.contains_key("range"));
        assert!(request.target.contains("versionId=version-7"));
    }
    let generic_error = match prisena_core::open_latest_revision(&workbench, &session_id).await {
        Ok(_) => panic!("remote Open Latest cannot reuse a Session's credential Generation"),
        Err(error) => error,
    };
    assert!(generic_error.contains("fresh Session-bound Access Lease"));
    let intent = prisena_core::remote_session_access_intent(&workbench, &session_id)
        .await
        .expect("resolve the source Session")
        .expect("remote Parquet Session mints one opaque reacquisition intent");
    let fresh_lease = authority
        .reacquire_session(intent)
        .await
        .expect("reacquire a fresh Generation for the exact retained Revision");
    let latest = prisena_core::open_latest_remote_revision_with_typed_error(
        &workbench,
        &session_id,
        fresh_lease,
        Some("open.latest.remote".to_owned()),
    )
    .await
    .expect("Open Latest uses the newly reacquired Generation");
    assert_ne!(latest.session_id(), session_id);
    assert_eq!(latest.source_path(), overview.source_path());
    assert!(prisena_core::close_inspection_session(&workbench, latest.session_id()).await);
    assert!(prisena_core::close_inspection_session(&workbench, &session_id).await);
}

#[tokio::test]
async fn closing_a_remote_session_cancels_its_in_flight_live_read_and_rejects_late_success() {
    let parquet_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/prisena-demo.parquet");
    let fixture = S3Fixture::spawn_with_bytes(
        FixtureBehavior {
            version: Some("version-close"),
            etag: Some(ETAG),
            get_identity_override: None,
            ignore_range: false,
            redirect_to: None,
        },
        std::fs::read(parquet_path).expect("read checked-in Parquet fixture"),
    )
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let lease = authority
        .acquire(AccessIntent {
            connection_id,
            connection_revision: revision,
            target: RegistryDerivedTarget::MountedRoot { mount_id },
        })
        .await
        .expect("acquire exact mounted-root capability");
    let workbench = Arc::new(Workbench::default());
    let overview = prisena_core::open_remote_parquet_file(
        &workbench,
        lease,
        "prisena-demo.parquet".to_owned(),
    )
    .await
    .expect("publish the remote Session before closing it");
    let session_id = overview.session_id().to_owned();

    fixture.replace_response_delay(Duration::from_secs(2));
    let requests_before_preview = fixture.requests().len();
    let preview_workbench = Arc::clone(&workbench);
    let preview_session_id = session_id.clone();
    let preview = tokio::spawn(async move {
        prisena_core::preview_parquet_data_with_typed_error(
            &preview_workbench,
            preview_session_id,
            None,
            prisena_core::parquet_inspection::ParquetPreviewScope::File,
            0,
            5,
        )
        .await
    });
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if fixture.requests().len() > requests_before_preview {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the live read dispatches before Session close");

    assert!(prisena_core::close_inspection_session(&workbench, &session_id).await);
    let failure = tokio::time::timeout(Duration::from_millis(500), preview)
        .await
        .expect("Session cancellation drops the pending HTTP future without waiting for its peer")
        .expect("the live-read task remains joinable")
        .expect_err("a response after Session close cannot publish Preview evidence");
    let failure = serde_json::to_value(failure).expect("serialize bounded cancellation failure");
    assert_eq!(failure["code"], "canceled", "{failure}");
    assert_eq!(failure["operation"], "preview");
    assert_eq!(failure["remoteReadSummary"]["outcome"], "failed");
    assert!(
        failure["remoteReadSummary"]["logicalRequests"]
            .as_u64()
            .is_some_and(|requests| requests >= 1),
        "Preview retains every cache-backed semantic read before its canceled witness"
    );
    assert_eq!(failure["remoteReadSummary"]["httpAttempts"], 1);
}

#[tokio::test]
async fn replaced_object_disables_only_session_live_reads_and_retains_structure() {
    let parquet_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/prisena-demo.parquet");
    let fixture = S3Fixture::spawn_with_bytes(
        FixtureBehavior {
            version: Some("version-7"),
            etag: Some(ETAG),
            get_identity_override: None,
            ignore_range: false,
            redirect_to: None,
        },
        std::fs::read(parquet_path).expect("read checked-in Parquet fixture"),
    )
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let lease = authority
        .acquire(AccessIntent {
            connection_id,
            connection_revision: revision,
            target: RegistryDerivedTarget::MountedRoot { mount_id },
        })
        .await
        .expect("acquire exact mounted-root capability");
    let workbench = Workbench::default();
    let overview = prisena_core::open_remote_parquet_file(
        &workbench,
        lease,
        "prisena-demo.parquet".to_owned(),
    )
    .await
    .expect("publish the original object Revision");
    let session_id = overview.session_id().to_owned();
    let retained_before = serde_json::to_value(
        prisena_core::get_row_groups(&workbench, session_id.clone(), None, 0, 500)
            .await
            .expect("read retained structure before replacement"),
    )
    .expect("serialize retained structure");

    fixture.replace_behavior(FixtureBehavior {
        version: Some("version-8"),
        etag: Some("\"replacement-etag\""),
        get_identity_override: None,
        ignore_range: false,
        redirect_to: None,
    });
    let requests_before_failure = fixture.requests().len();

    let failure = prisena_core::preview_parquet_data_with_typed_error(
        &workbench,
        session_id.clone(),
        None,
        prisena_core::parquet_inspection::ParquetPreviewScope::File,
        0,
        5,
    )
    .await
    .expect_err("same-key replacement must fail the bound Revision");
    let failure = serde_json::to_value(failure).expect("serialize typed replacement failure");
    assert_eq!(failure["code"], "objectChanged", "{failure}");
    assert_eq!(failure["operation"], "preview");
    assert_eq!(failure["scope"], session_id);
    assert_eq!(failure["availabilityEffect"], "sessionLiveReadsUnavailable");
    assert_eq!(failure["nextAction"], "openLatestRevision");
    assert_eq!(failure["remoteReadSummary"]["outcome"], "failed");
    assert!(
        fixture.requests().len() > requests_before_failure,
        "the first live operation must perform a final guarded witness"
    );
    let requests_after_failure = fixture.requests().len();

    let retained_after = serde_json::to_value(
        prisena_core::get_row_groups(&workbench, session_id.clone(), None, 0, 500)
            .await
            .expect("retained structure remains available after replacement"),
    )
    .expect("serialize retained structure after replacement");
    assert_eq!(retained_after, retained_before);

    let repeated = prisena_core::get_parquet_page_detail_with_typed_error(
        &workbench,
        session_id.clone(),
        None,
        0,
        0,
        0,
    )
    .await
    .expect_err("a definitive object replacement remains monotonic");
    let repeated = serde_json::to_value(repeated).expect("serialize repeated failure");
    assert_eq!(repeated["code"], "objectChanged", "{repeated}");
    assert!(repeated.get("remoteReadSummary").is_none());

    let query = prisena_core::run_query_with_typed_error(
        &workbench,
        &session_id,
        "SELECT trip_id FROM data".to_owned(),
        5,
    )
    .await;
    let Err(query) = query else {
        panic!("the replaced Revision cannot publish a Run")
    };
    let query = serde_json::to_value(query).expect("serialize typed Query failure");
    assert_eq!(query["code"], "objectChanged", "{query}");
    assert_eq!(query["operation"], "query");
    assert_eq!(query["nextAction"], "openLatestRevision");
    assert!(query.get("remoteReadSummary").is_none());
    assert_eq!(
        fixture.requests().len(),
        requests_after_failure,
        "monotonic invalidation rejects later live reads before cache or dispatch"
    );
}

#[tokio::test]
async fn definitive_remote_failure_monotonically_disables_live_reads_only() {
    let parquet_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/prisena-demo.parquet");
    let fixture = S3Fixture::spawn_with_bytes(
        FixtureBehavior {
            version: Some("version-7"),
            etag: Some(ETAG),
            get_identity_override: None,
            ignore_range: false,
            redirect_to: None,
        },
        std::fs::read(parquet_path).expect("read checked-in Parquet fixture"),
    )
    .await;
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let (mut authority, connection_id, old_revision, mount_id) =
        authority_with_mount(config.path(), &fixture.endpoint).await;
    let lease = authority
        .acquire(AccessIntent {
            connection_id: connection_id.clone(),
            connection_revision: old_revision.clone(),
            target: RegistryDerivedTarget::MountedRoot { mount_id },
        })
        .await
        .expect("acquire old Revision capability");
    let workbench = prisena_core::Workbench::default();
    let overview = prisena_core::open_remote_parquet_file(
        &workbench,
        lease,
        "prisena-demo.parquet".to_owned(),
    )
    .await
    .expect("publish remote Session before revocation");
    let session_id = overview.session_id().to_owned();

    let revised = authority
        .apply(ConnectionChangeIntent::ReplaceConnectionAccess {
            expected_document_revision: 2,
            connection_id: connection_id.clone(),
            expected_connection_revision: old_revision.clone(),
            endpoint: ConnectionEndpoint::Custom {
                base_url: fixture.endpoint.clone(),
                signing_region: "us-west-2".to_owned(),
                default_bucket_region: "us-west-2".to_owned(),
            },
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential: CredentialChangeIntent::KeepCurrent,
        })
        .expect("publish replacement Connection Revision");
    let ConnectionMutationOutcome::Applied(revised) = revised else {
        panic!("keeping the credential binding needs no handoff")
    };
    let ConnectionMutationTarget::Connection {
        connection_revision: current_revision,
        ..
    } = revised.target
    else {
        panic!("replacement returns the new Revision")
    };
    let revocation = authority
        .revoke_previous(&connection_id, &current_revision)
        .expect("revoke the Session's old Revision");
    assert_eq!(revocation.revoked_revision_count, 1);
    assert_eq!(revocation.affected_active_lease_count, 1);
    let requests_before_failure = fixture.requests().len();

    let intent = prisena_core::remote_session_access_intent(&workbench, &session_id)
        .await
        .expect("resolve source Session")
        .expect("remote Session retains an opaque reacquisition intent");
    let reacquisition = authority
        .reacquire_session(intent)
        .await
        .expect_err("the revoked exact Revision cannot mint a fresh Generation");
    let reacquisition = serde_json::to_value(prisena_core::remote_open_reacquisition_error(
        session_id.clone(),
        reacquisition,
    ))
    .expect("serialize bounded reacquisition failure");
    assert_eq!(reacquisition["code"], "revoked", "{reacquisition}");
    assert_eq!(reacquisition["operation"], "open");
    assert_eq!(reacquisition["nextAction"], "reopenFromCurrentRoot");
    assert!(reacquisition.get("remoteReadSummary").is_none());

    let first = prisena_core::preview_parquet_data_with_typed_error(
        &workbench,
        session_id.clone(),
        None,
        prisena_core::parquet_inspection::ParquetPreviewScope::File,
        0,
        5,
    )
    .await
    .expect_err("revocation rejects even a cached live read");
    let first = serde_json::to_value(&first).expect("serialize typed remote Preview failure");
    assert_eq!(first["code"], "revoked", "{first}");
    assert_eq!(first["operation"], "preview");
    assert_eq!(first["scope"], session_id);
    assert_eq!(first["availabilityEffect"], "sessionLiveReadsUnavailable");
    assert_eq!(first["nextAction"], "reopenFromCurrentRoot");
    assert_eq!(first["remoteReadSummary"]["outcome"], "failed");
    let serialized = first.to_string();
    for forbidden in [
        &fixture.endpoint,
        "fixture-access-key",
        "fixture-secret-key",
        ETAG,
        "version-7",
        "authorization",
    ] {
        assert!(
            !serialized.contains(forbidden),
            "typed remote failure leaked a transport or credential marker"
        );
    }

    let second = prisena_core::preview_parquet_data_with_typed_error(
        &workbench,
        session_id.clone(),
        None,
        prisena_core::parquet_inspection::ParquetPreviewScope::File,
        0,
        5,
    )
    .await
    .expect_err("the definitive failure remains monotonic");
    let second = serde_json::to_value(second).expect("serialize retained failure state");
    assert_eq!(second["code"], "revoked", "{second}");
    assert_eq!(second["nextAction"], "reopenFromCurrentRoot");
    assert!(second.get("remoteReadSummary").is_none());

    let query = prisena_core::run_query_with_typed_error(
        &workbench,
        &session_id,
        "SELECT trip_id FROM data".to_owned(),
        5,
    )
    .await;
    let Err(query) = query else {
        panic!("a revoked Session cannot publish a successful Run")
    };
    let query = serde_json::to_value(query).expect("serialize typed remote Query failure");
    assert_eq!(query["code"], "revoked", "{query}");
    assert_eq!(query["operation"], "query");
    assert_eq!(query["nextAction"], "reopenFromCurrentRoot");
    assert!(query.get("remoteReadSummary").is_none());
    assert_eq!(fixture.requests().len(), requests_before_failure);

    let groups = prisena_core::get_row_groups(&workbench, session_id, None, 0, 5)
        .await
        .expect("retained structure remains readable after live invalidation");
    assert!(
        serde_json::to_value(groups).unwrap()["total"]
            .as_u64()
            .unwrap()
            > 0
    );
}
