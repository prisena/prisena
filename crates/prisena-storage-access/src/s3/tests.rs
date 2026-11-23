use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::sync::Condvar;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::{
    BoundFile, LIST_DIRECTORY_ENVELOPE, OPEN_ENVELOPE, OperationEnvelope, PHYSICAL_READ_ENVELOPE,
    RangeReply, RemoteLocator, StorageAccess, StorageSessionHandle,
};

use super::*;

const DATE: &str = "Sat, 31 Oct 2026 12:00:00 GMT";
const ORACLE: &[u8] = include_bytes!("../../../../test-data/prisena-demo.parquet");

#[derive(Default)]
struct ExampleCredentials(AtomicUsize);

impl S3CredentialSource for ExampleCredentials {
    fn read_s3_credentials(
        &self,
        key: &StorageSessionKey,
    ) -> Result<S3StaticCredential, StorageFailure> {
        self.0.fetch_add(1, Ordering::Relaxed);
        S3StaticCredential::new(
            key.credential_binding.clone(),
            Zeroizing::new("AKIDEXAMPLE".into()),
            Zeroizing::new("non-production secret".into()),
            Some(Zeroizing::new("example-session-token".into())),
        )
    }
}

struct SavedAnonymousSource(Mutex<StorageSessionKey>);

impl S3CredentialSource for SavedAnonymousSource {
    fn authorize_anonymous_s3(&self, key: &StorageSessionKey) -> Result<(), StorageFailure> {
        if *lock(&self.0) == *key {
            Ok(())
        } else {
            Err(StorageFailure::Revoked)
        }
    }

    fn read_s3_credentials(
        &self,
        _: &StorageSessionKey,
    ) -> Result<S3StaticCredential, StorageFailure> {
        Err(StorageFailure::CredentialUnavailable)
    }

    fn authorize_opened_anonymous_s3(&self, key: &StorageSessionKey) -> Result<(), StorageFailure> {
        let current = lock(&self.0);
        if current.connection_id == key.connection_id
            && current.credential_binding == key.credential_binding
            && current.trust_epoch == key.trust_epoch
        {
            Ok(())
        } else {
            Err(StorageFailure::Revoked)
        }
    }
}

#[tokio::test]
async fn a_stale_browse_cannot_dispatch_or_revoke_an_already_opened_source() {
    let (origin, url) = listener().await;
    let server = tokio::spawn(serve(origin, vec![head_response("one", 6, "null")]));
    let key = StorageSessionKey {
        connection_id: "connection".into(),
        connection_revision: "previous".into(),
        credential_binding: "binding".into(),
        trust_epoch: 0,
    };
    let source = Arc::new(SavedAnonymousSource(Mutex::new(key.clone())));
    let access = StorageAccess::new().unwrap();
    access.install_s3_credential_source(source.clone()).unwrap();
    let session = || {
        access
            .s3_session(
                key.clone(),
                S3Endpoint::Custom {
                    base_url: url.clone(),
                    signing_region: "us-east-1".into(),
                },
                S3Transport::HttpCleartext,
                S3Addressing::PathStyle,
                false,
            )
            .unwrap()
    };
    let original = session();
    let pending = scope(&access, original, LIST_DIRECTORY_ENVELOPE);
    access.prepare_s3_operation(pending, false).await.unwrap();
    lock(&source.0).connection_revision = "replacement".into();
    access.drain_session_key(&key);
    let recreated = session();
    assert_ne!(recreated, original);
    let opened = scope(&access, recreated, OPEN_ENVELOPE);
    access
        .prepare_opened_s3_source(opened, false)
        .await
        .unwrap();
    let stale = scope(&access, recreated, LIST_DIRECTORY_ENVELOPE);
    let refusal = access.prepare_s3_operation(stale, false).await.unwrap_err();
    assert_eq!(refusal.reason, StorageFailure::Revoked);
    assert_eq!(refusal.usage.physical_attempts, 0);
    assert!(
        access
            .begin_operation(recreated, LIST_DIRECTORY_ENVELOPE, None)
            .is_err()
    );
    assert_eq!(
        head(&access, opened, object(b"sample"))
            .await
            .witness
            .file_len(),
        6
    );
    let requests = server.await.unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].starts_with("HEAD /owner/sample HTTP/1.1\r\n"));
}

struct ExpiringCredentials(SystemTime);

impl S3CredentialSource for ExpiringCredentials {
    fn read_s3_credentials(
        &self,
        key: &StorageSessionKey,
    ) -> Result<S3StaticCredential, StorageFailure> {
        ExampleCredentials::default()
            .read_s3_credentials(key)
            .map(|credential| credential.with_expiry(Some(self.0)))
    }
}

#[tokio::test]
async fn temporary_credentials_expire_while_the_http_client_is_preparing() {
    let (_origin, url) = listener().await;
    let expiry = SystemTime::now() + Duration::from_secs(1);
    let access = Arc::new(StorageAccess::new().unwrap());
    let mut backend = S3Backend::new(
        S3Endpoint::Custom {
            base_url: url,
            signing_region: "us-east-1".into(),
        },
        S3Transport::HttpCleartext,
        S3Addressing::PathStyle,
        S3Authentication::Static(Arc::new(ExpiringCredentials(expiry))),
    )
    .unwrap();
    let (announce, started) = tokio::sync::oneshot::channel();
    let announce = Mutex::new(Some(announce));
    let ready = Arc::new((Mutex::new(false), Condvar::new()));
    backend.before_client = Some(Arc::new({
        let ready = Arc::clone(&ready);
        move || {
            lock(&announce).take().unwrap().send(()).unwrap();
            let (released, _) = ready
                .1
                .wait_timeout_while(lock(&ready.0), Duration::from_secs(3), |released| {
                    !*released
                })
                .unwrap();
            assert!(*released);
        }
    }));
    let session = access
        .session(
            StorageSessionKey {
                connection_id: "connection".into(),
                connection_revision: "revision".into(),
                credential_binding: "binding".into(),
                trust_epoch: 0,
            },
            || backend,
        )
        .unwrap();
    let scope = scope(&access, session, OPEN_ENVELOPE);
    let failed = tokio::spawn({
        let access = Arc::clone(&access);
        async move {
            access
                .stat(StatRequest {
                    scope,
                    locator: object(b"sample"),
                    kind: StatKind::FileWitness,
                })
                .await
        }
    });
    started.await.unwrap();
    let remaining = expiry.duration_since(SystemTime::now()).unwrap_or_default();
    tokio::time::sleep(remaining + Duration::from_millis(25)).await;
    *lock(&ready.0) = true;
    ready.1.notify_all();
    let failure = failed.await.unwrap().unwrap_err();
    assert_eq!(failure.reason, StorageFailure::CredentialExpired);
    assert_eq!(failure.usage.physical_attempts, 0);
}

struct HeldCredentials {
    announced: tokio::sync::mpsc::UnboundedSender<()>,
    released: Mutex<bool>,
    release_signal: Condvar,
    loaded: ExampleCredentials,
}

impl HeldCredentials {
    fn new() -> (Arc<Self>, tokio::sync::mpsc::UnboundedReceiver<()>) {
        let (announced, started) = tokio::sync::mpsc::unbounded_channel();
        let source = Self {
            announced,
            released: Mutex::new(false),
            release_signal: Condvar::new(),
            loaded: ExampleCredentials::default(),
        };
        (Arc::new(source), started)
    }

    fn release(&self) {
        *lock(&self.released) = true;
        self.release_signal.notify_all();
    }
}

impl S3CredentialSource for HeldCredentials {
    fn read_s3_credentials(
        &self,
        key: &StorageSessionKey,
    ) -> Result<S3StaticCredential, StorageFailure> {
        self.announced.send(()).unwrap();
        let (released, _) = self
            .release_signal
            .wait_timeout_while(lock(&self.released), Duration::from_secs(3), |ready| {
                !*ready
            })
            .unwrap();
        assert!(*released);
        self.loaded.read_s3_credentials(key)
    }
}

fn session(
    access: &StorageAccess,
    url: String,
    authentication: S3Authentication,
) -> StorageSessionHandle {
    let backend = S3Backend::new(
        S3Endpoint::Custom {
            base_url: url,
            signing_region: "us-east-1".into(),
        },
        S3Transport::HttpCleartext,
        S3Addressing::PathStyle,
        authentication,
    )
    .unwrap();
    let key = StorageSessionKey {
        connection_id: "connection".into(),
        connection_revision: "revision".into(),
        credential_binding: "selected-binding".into(),
        trust_epoch: 7,
    };
    access.session(key, || backend).unwrap()
}

fn scope(
    access: &StorageAccess,
    session: StorageSessionHandle,
    envelope: OperationEnvelope,
) -> RequestScope {
    RequestScope {
        session,
        operation: access.begin_operation(session, envelope, None).unwrap(),
    }
}

fn object(key: &[u8]) -> RemoteLocator {
    S3Location::new_object("owner", "us-east-1", key)
        .unwrap()
        .into()
}

fn directory(key: &[u8]) -> RemoteLocator {
    S3Location::new_prefix("owner", "us-east-1", key)
        .unwrap()
        .into()
}

async fn head(access: &StorageAccess, scope: RequestScope, locator: RemoteLocator) -> BoundFile {
    let reply = access
        .stat(StatRequest {
            scope,
            locator: locator.clone(),
            kind: StatKind::FileWitness,
        })
        .await
        .unwrap();
    assert_eq!(reply.usage.logical_requests, 1);
    assert_eq!(reply.usage.physical_attempts, 1);
    assert_eq!(reply.usage.source_bytes, 0);
    assert!(reply.usage.wire_bytes > 0);
    BoundFile {
        locator,
        witness: reply.value.witness.unwrap(),
    }
}

async fn range(
    access: &StorageAccess,
    scope: RequestScope,
    file: BoundFile,
    offset: u64,
    length: u32,
) -> Result<RangeReply, crate::StorageError> {
    access
        .read_range(ReadRangeRequest {
            scope,
            file,
            offset,
            length,
        })
        .await
}

fn head_response(tag: &str, size: u64, version: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {size}\r\nETag: \"{tag}\"\r\nLast-Modified: {DATE}\r\nx-amz-version-id: {version}\r\n\r\n",
    )
}

fn range_response(extra_headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 206 Partial Content\r\nConnection: close\r\nContent-Length: 3\r\nContent-Range: bytes 1-3/6\r\nETag: \"one\"\r\nLast-Modified: {DATE}\r\n{extra_headers}\r\n{body}"
    )
}

async fn listener() -> (TcpListener, String) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    (listener, url)
}

async fn read_header(socket: &mut TcpStream) -> String {
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        assert!(request.len() < 8 * 1024);
        request.push(socket.read_u8().await.unwrap());
    }
    String::from_utf8(request).unwrap()
}

async fn serve(listener: TcpListener, responses: Vec<String>) -> Vec<String> {
    let mut requests = Vec::new();
    for response in responses {
        let (mut socket, _) = listener.accept().await.unwrap();
        requests.push(read_header(&mut socket).await);
        socket.write_all(response.as_bytes()).await.unwrap();
    }
    requests
}

#[tokio::test]
async fn guarded_ranges_pin_object_and_version_in_the_original_read_operation() {
    let (origin, url) = listener().await;
    let server = tokio::spawn(serve(
        origin,
        vec![
            head_response("one", 6, "v+=/"),
            range_response("x-amz-version-id: v+=/\r\n", "bcd"),
            head_response("two", 6, "v2"),
            "HTTP/1.1 412 Precondition Failed\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
                .into(),
        ],
    ));
    let access = StorageAccess::new().unwrap();
    let credentials = Arc::new(ExampleCredentials::default());
    let session = session(&access, url, S3Authentication::Static(credentials.clone()));
    let first_scope = scope(&access, session, OPEN_ENVELOPE);
    let other_scope = scope(&access, session, OPEN_ENVELOPE);
    let locator = object(b"/d//%41+\xff");
    let original = head(&access, first_scope, locator.clone()).await;
    let other_error = range(&access, other_scope, original.clone(), 1, 3)
        .await
        .unwrap_err();
    assert_eq!(other_error.reason, StorageFailure::PermissionDenied);
    assert_eq!(other_error.usage.physical_attempts, 0);

    let reply = range(&access, first_scope, original.clone(), 1, 3)
        .await
        .unwrap();
    assert_eq!(reply.value.as_bytes(), b"bcd");
    assert_eq!(reply.usage.logical_requests, 1);
    assert_eq!(reply.usage.physical_attempts, 1);
    assert_eq!(reply.usage.source_bytes, 3);
    assert!(reply.usage.wire_bytes > 3);
    let latest = head(&access, first_scope, locator).await;
    assert_ne!(original.witness, latest.witness);
    let changed = range(&access, first_scope, latest, 1, 3).await.unwrap_err();
    assert_eq!(changed.reason, StorageFailure::SourceChanged);
    assert_eq!(changed.usage.physical_attempts, 0);
    let refused = range(&access, first_scope, original, 1, 3)
        .await
        .unwrap_err();
    assert_eq!(refused.reason, StorageFailure::SourceChanged);
    assert_eq!(refused.usage.physical_attempts, 1);
    assert_eq!(refused.usage.source_bytes, 0);
    assert!(refused.usage.wire_bytes >= 512 * 1024);

    let requests = server.await.unwrap();
    assert_eq!(
        reply.usage.wire_bytes,
        (requests[1].len() + range_response("x-amz-version-id: v+=/\r\n", "bcd").len()) as u64,
    );
    assert!(requests[0].starts_with("HEAD /owner//d//%2541%2B%FF HTTP/1.1\r\n"));
    assert!(requests[2].starts_with("HEAD /owner//d//%2541%2B%FF HTTP/1.1\r\n"));
    for request in [&requests[1], &requests[3]] {
        assert!(
            request.starts_with("GET /owner//d//%2541%2B%FF?versionId=v%2B%3D%2F HTTP/1.1\r\n")
        );
        let fields = request.to_ascii_lowercase();
        assert!(fields.contains("\r\nrange: bytes=1-3\r\n"));
        assert!(fields.contains("\r\nif-match: \"one\"\r\n"));
        assert!(fields.contains(
            "signedheaders=host;if-match;range;x-amz-content-sha256;x-amz-date;x-amz-security-token"
        ));
    }
    assert_eq!(credentials.0.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn malformed_and_changed_range_replies_cannot_publish_a_buffer() {
    let correct = range_response("", "bcd");
    let cases = [
        (
            correct.replace("206 Partial Content", "200 OK"),
            StorageFailure::Protocol,
        ),
        (
            correct.replace("1-3/6", "1-3/7"),
            StorageFailure::SourceChanged,
        ),
        (correct.replace("1-3/6", "2-4/6"), StorageFailure::Protocol),
        (
            correct.replace("\"one\"", "\"two\""),
            StorageFailure::SourceChanged,
        ),
        (
            correct.replace("12:00:00 GMT", "12:00:01 GMT"),
            StorageFailure::SourceChanged,
        ),
        (
            range_response("x-amz-version-id: unexpected\r\n", "bcd"),
            StorageFailure::SourceChanged,
        ),
        (
            range_response("Content-Encoding: gzip\r\n", "bcd"),
            StorageFailure::Protocol,
        ),
        (
            range_response("ETag: \"one\"\r\n", "bcd"),
            StorageFailure::Protocol,
        ),
        (range_response("", "bc"), StorageFailure::Protocol),
    ];
    for (response, expected) in cases {
        let (origin, url) = listener().await;
        let server = tokio::spawn(serve(
            origin,
            vec![head_response("one", 6, "null"), response],
        ));
        let access = StorageAccess::new().unwrap();
        let session = session(&access, url, S3Authentication::Anonymous);
        let read = scope(&access, session, OPEN_ENVELOPE);
        let file = head(&access, read, object(b"sample")).await;
        let failure = range(&access, read, file, 1, 3).await.unwrap_err();
        assert_eq!(failure.reason, expected);
        assert_eq!(failure.usage.physical_attempts, 1);
        assert!(failure.usage.source_bytes < 3);
        assert!(failure.usage.wire_bytes >= 512 * 1024);
        let requests = server.await.unwrap();
        assert!(requests[1].starts_with("GET /owner/sample HTTP/1.1\r\n"));
        assert!(
            !requests[1]
                .to_ascii_lowercase()
                .contains("\r\nauthorization:")
        );
    }
}

#[tokio::test]
async fn wire_usage_measures_the_final_http_head_exposed_by_the_transport() {
    let (origin, url) = listener().await;
    let head = head_response("one", 6, "null");
    let response = format!("HTTP/1.1 103 Early Hints\r\nLink: </other>; rel=preload\r\n\r\n{head}");
    let server = tokio::spawn(serve(origin, vec![response]));
    let access = StorageAccess::new().unwrap();
    let session = session(&access, url, S3Authentication::Anonymous);
    let operation = scope(&access, session, OPEN_ENVELOPE);
    let reply = access
        .stat(StatRequest {
            scope: operation,
            locator: object(b"sample"),
            kind: StatKind::FileWitness,
        })
        .await
        .unwrap();
    assert_eq!(reply.usage.physical_attempts, 1);
    assert_eq!(reply.usage.source_bytes, 0);
    assert_eq!(reply.value.witness.unwrap().file_len(), 6);
    let requests = server.await.unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        reply.usage.wire_bytes,
        (requests[0].len() + head.len()) as u64
    );
}

#[tokio::test]
async fn cancellation_drops_the_partial_response_and_the_http_connection() {
    let (origin, url) = listener().await;
    let (started, saw_start) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut head_socket, _) = origin.accept().await.unwrap();
        assert!(read_header(&mut head_socket).await.starts_with("HEAD "));
        head_socket
            .write_all(head_response("one", 6, "null").as_bytes())
            .await
            .unwrap();
        drop(head_socket);
        let (mut socket, _) = origin.accept().await.unwrap();
        assert!(read_header(&mut socket).await.starts_with("GET "));
        socket
            .write_all(range_response("", "bc").as_bytes())
            .await
            .unwrap();
        started.send(()).unwrap();
        let error = tokio::time::timeout(Duration::from_secs(2), socket.read_u8())
            .await
            .expect("the backend must close a canceled transfer")
            .unwrap_err();
        assert!(matches!(
            error.kind(),
            ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset
        ));
    });
    let access = Arc::new(StorageAccess::new().unwrap());
    let session = session(&access, url, S3Authentication::Anonymous);
    let read = scope(&access, session, OPEN_ENVELOPE);
    let file = head(&access, read, object(b"sample")).await;
    let call = tokio::spawn({
        let access = access.clone();
        async move { range(&access, read, file, 1, 3).await }
    });
    saw_start.await.unwrap();
    access.cancel_operation(read.operation);
    let failure = call.await.unwrap().unwrap_err();
    assert_eq!(failure.reason, StorageFailure::Canceled);
    assert_eq!(failure.usage.physical_attempts, 1);
    assert!(failure.usage.source_bytes < 3);
    assert!(failure.usage.wire_bytes >= 512 * 1024);
    server.await.unwrap();
}

#[tokio::test]
async fn canceling_one_call_does_not_duplicate_the_operations_vault_read() {
    let (origin, url) = listener().await;
    let server = tokio::spawn(serve(origin, vec![head_response("one", 6, "null")]));
    let access = Arc::new(StorageAccess::new().unwrap());
    let (credentials, mut started) = HeldCredentials::new();
    let session = session(&access, url, S3Authentication::Static(credentials.clone()));
    let operation = scope(&access, session, OPEN_ENVELOPE);
    let request = StatRequest {
        scope: operation,
        locator: object(b"sample"),
        kind: StatKind::FileWitness,
    };
    let first = tokio::spawn({
        let access = access.clone();
        let request = request.clone();
        async move { access.stat(request).await }
    });
    started.recv().await.unwrap();
    first.abort();
    assert!(first.await.unwrap_err().is_cancelled());

    let second = tokio::spawn(async move { access.stat(request).await });
    let duplicated = tokio::time::timeout(Duration::from_millis(100), started.recv()).await;
    credentials.release();
    assert!(duplicated.is_err());
    assert!(second.await.unwrap().unwrap().value.witness.is_some());
    assert_eq!(credentials.loaded.0.load(Ordering::Relaxed), 1);
    assert_eq!(server.await.unwrap().len(), 1);
}

#[tokio::test]
async fn draining_only_allows_an_operations_already_acquired_credentials() {
    let (origin, url) = listener().await;
    let server = tokio::spawn(serve(origin, vec![head_response("one", 6, "null"); 2]));
    let access = StorageAccess::new().unwrap();
    let credentials = Arc::new(ExampleCredentials::default());
    let session = session(&access, url, S3Authentication::Static(credentials.clone()));
    let acquired = scope(&access, session, OPEN_ENVELOPE);
    let waiting = scope(&access, session, OPEN_ENVELOPE);
    let locator = object(b"sample");
    let first = head(&access, acquired, locator.clone()).await;
    access.set_vault_locked(true);
    access.set_vault_locked(false);

    let error = access
        .stat(StatRequest {
            scope: waiting,
            locator: locator.clone(),
            kind: StatKind::FileWitness,
        })
        .await
        .unwrap_err();
    assert_eq!(error.reason, StorageFailure::CredentialUnavailable);
    assert_eq!(error.usage.physical_attempts, 0);
    assert_eq!(
        head(&access, acquired, locator).await.witness,
        first.witness
    );
    assert_eq!(credentials.0.load(Ordering::Relaxed), 1);
    assert_eq!(server.await.unwrap().len(), 2);
}

#[tokio::test]
async fn vault_lock_withdraws_an_unpublished_s3_credential() {
    let (_origin, url) = listener().await;
    let access = Arc::new(StorageAccess::new().unwrap());
    let (credentials, mut started) = HeldCredentials::new();
    let session = session(&access, url, S3Authentication::Static(credentials.clone()));
    let operation = scope(&access, session, OPEN_ENVELOPE);
    let request = StatRequest {
        scope: operation,
        locator: object(b"sample"),
        kind: StatKind::FileWitness,
    };
    let call = tokio::spawn({
        let access = access.clone();
        async move { access.stat(request).await }
    });
    started.recv().await.unwrap();
    access.set_vault_locked(true);
    access.set_vault_locked(false);
    credentials.release();
    let error = call.await.unwrap().unwrap_err();
    assert_eq!(error.reason, StorageFailure::CredentialUnavailable);
    assert_eq!(error.usage.physical_attempts, 0);
    assert_eq!(credentials.loaded.0.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn operation_budget_refuses_an_unfunded_s3_read_before_dispatch() {
    let (origin, url) = listener().await;
    let server = tokio::spawn(serve(
        origin,
        vec![head_response("one", 8 * 1024 * 1024, "null")],
    ));
    let access = StorageAccess::new().unwrap();
    let session = session(&access, url, S3Authentication::Anonymous);
    let read = scope(&access, session, PHYSICAL_READ_ENVELOPE);
    let file = head(&access, read, object(b"sample")).await;
    let failure = range(&access, read, file, 0, 4 * 1024 * 1024 + 1)
        .await
        .unwrap_err();
    assert_eq!(
        failure.reason,
        StorageFailure::Limit(LimitAxis::SourceBytes)
    );
    assert_eq!(failure.usage.physical_attempts, 0);
    assert_eq!(server.await.unwrap().len(), 1);
}

#[tokio::test]
async fn list_refuses_a_redirect_and_an_oversized_advertised_body() {
    let (origin, url) = listener().await;
    let server = tokio::spawn(serve(origin, vec![
        "HTTP/1.1 307 Temporary Redirect\r\nLocation: /other/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", MAX_LIST_BODY_BYTES + 1),
    ]));
    let access = StorageAccess::new().unwrap();
    let session = session(&access, url, S3Authentication::Anonymous);
    let read = scope(&access, session, LIST_DIRECTORY_ENVELOPE);
    let call = ListRequest {
        scope: read,
        directory: directory(b"p/"),
        max_entries: 10,
        continuation: None,
    };
    let redirect = access.list(call.clone()).await.unwrap_err();
    assert_eq!(redirect.reason, StorageFailure::Protocol);
    assert_eq!(redirect.usage.physical_attempts, 1);
    let too_large = access.list(call).await.unwrap_err();
    assert_eq!(
        too_large.reason,
        StorageFailure::Limit(LimitAxis::ProtocolInput)
    );
    assert!(too_large.usage.wire_bytes >= 512 * 1024);
    assert_eq!(too_large.usage.source_bytes, 0);
    let requests = server.await.unwrap();
    assert!(requests.iter().all(|request| {
        request.starts_with("GET /owner/?delimiter=%2F&encoding-type=url&list-type=2&max-keys=10&prefix=p%2F HTTP/1.1")
    }));
}

#[tokio::test]
async fn oversized_chunked_list_charges_bytes_received_past_the_parser_limit() {
    let (origin, url) = listener().await;
    let server = tokio::spawn(async move {
        let (mut socket, _) = origin.accept().await.unwrap();
        assert!(read_header(&mut socket).await.starts_with("GET "));
        let header = format!(
            "HTTP/1.1 200 OK\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n",
            MAX_LIST_BODY_BYTES + 1,
        );
        socket.write_all(header.as_bytes()).await.unwrap();
        let chunk = [b' '; 8 * 1024];
        for _ in 0..MAX_LIST_BODY_BYTES / chunk.len() {
            socket.write_all(&chunk).await.unwrap();
        }
        socket.write_all(b"X").await.unwrap();
    });
    let access = StorageAccess::new().unwrap();
    let session = session(&access, url, S3Authentication::Anonymous);
    let operation = scope(&access, session, LIST_DIRECTORY_ENVELOPE);
    let failure = access
        .list(ListRequest {
            scope: operation,
            directory: directory(b""),
            max_entries: 2,
            continuation: None,
        })
        .await
        .unwrap_err();
    assert_eq!(
        failure.reason,
        StorageFailure::Limit(LimitAxis::ProtocolInput)
    );
    assert!(failure.usage.wire_bytes > MAX_LIST_BODY_BYTES as u64);
    assert_eq!(failure.usage.source_bytes, 0);
    server.await.unwrap();
}

#[tokio::test]
#[ignore = "run with the owned loopback S3 fixture from #1233"]
async fn restored_fixture_serves_listing_and_the_exact_guarded_parquet_bytes() {
    let url = std::env::var("PRISENA_S3_FIXTURE_URL").expect("set the owned loopback fixture URL");
    let access = StorageAccess::new().unwrap();
    let credentials = Arc::new(ExampleCredentials::default());
    let session = session(&access, url, S3Authentication::Static(credentials.clone()));
    let browse = scope(&access, session, LIST_DIRECTORY_ENVELOPE);
    let mut call = ListRequest {
        scope: browse,
        directory: directory(b"big/"),
        max_entries: 2,
        continuation: None,
    };
    let page1 = access.list(call.clone()).await.unwrap();
    assert_eq!(
        page1
            .value
            .entries
            .iter()
            .map(|entry| entry.name.as_bytes())
            .collect::<Vec<_>>(),
        [b"part-00000.parquet", b"part-00001.parquet"]
    );
    assert_eq!(page1.usage.logical_requests, 1);
    assert_eq!(page1.usage.physical_attempts, 1);
    assert_eq!(page1.usage.source_bytes, 0);
    assert!(page1.usage.wire_bytes > 0);
    call.continuation = page1.value.continuation;
    assert!(call.continuation.is_some());
    let page2 = access.list(call).await.unwrap();
    assert_eq!(
        page2.value.entries[0].name.as_bytes(),
        b"part-00002.parquet"
    );

    let names = access
        .list(ListRequest {
            scope: browse,
            directory: directory(b"names/"),
            max_entries: 100,
            continuation: None,
        })
        .await
        .unwrap()
        .value;
    assert_eq!(names.inspected_entries, 21);
    assert_eq!(names.unrepresentable_entries, 1);
    assert_eq!(names.entries.len(), 20);
    for literal in [
        b"raw-\xff.bin".as_slice(),
        b"plus+sign.txt",
        b"percent%41.txt",
        b"with space.txt",
    ] {
        assert!(
            names
                .entries
                .iter()
                .any(|entry| entry.name.as_bytes() == literal)
        );
    }
    access.finish_operation(browse.operation);

    let read = scope(&access, session, OPEN_ENVELOPE);
    let selected = object(b"oracle/prisena-demo.parquet");
    let original = head(&access, read, selected.clone()).await;
    let RevisionWitness::S3(witness) = &original.witness else {
        panic!("a witnessed S3 object");
    };
    assert_eq!(witness.file_len(), ORACLE.len() as u64);
    assert_eq!(
        witness.etag(),
        "\"78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588\""
    );
    for start in [0, ORACLE.len() - 4096] {
        let reply = range(&access, read, original.clone(), start as u64, 4096)
            .await
            .unwrap();
        assert_eq!(reply.value.as_bytes(), &ORACLE[start..start + 4096]);
        assert_eq!(reply.usage.source_bytes, 4096);
        assert!(reply.usage.wire_bytes > 4096);
        assert_eq!(reply.usage.physical_attempts, 1);
    }
    assert_eq!(
        head(&access, read, selected).await.witness,
        original.witness
    );
    access.finish_operation(read.operation);
    assert_eq!(credentials.0.load(Ordering::Relaxed), 2);
}
