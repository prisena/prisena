use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

use super::*;
use crate::{LIST_DIRECTORY_ENVELOPE, RequestScope, lock};

struct FixtureSource {
    key: StorageSessionKey,
    secret: FixtureSecret,
    observations: Mutex<Vec<(ObservedHostKey, HostKeyDecision)>>,
    acquisitions: AtomicUsize,
    review_pending: AtomicBool,
}

enum FixtureSecret {
    Password(Zeroizing<String>),
    Key {
        openssh: Zeroizing<String>,
        passphrase: Zeroizing<String>,
    },
}

impl From<&str> for FixtureSecret {
    fn from(password: &str) -> Self {
        Self::Password(Zeroizing::new(password.to_owned()))
    }
}

impl SftpBindingSource for FixtureSource {
    fn authorize_connect(&self, key: &StorageSessionKey) -> Result<(), StorageFailure> {
        if key != &self.key {
            return Err(StorageFailure::Revoked);
        }
        if self.review_pending.load(Ordering::Acquire) {
            return Err(StorageFailure::TrustChanged);
        }
        Ok(())
    }

    fn acquire(&self, key: &StorageSessionKey) -> Result<SftpSecret, StorageFailure> {
        self.acquisitions.fetch_add(1, Ordering::AcqRel);
        if key != &self.key {
            return Err(StorageFailure::Revoked);
        }
        Ok(match &self.secret {
            FixtureSecret::Password(password) => SftpSecret::Password(password.clone()),
            FixtureSecret::Key {
                openssh,
                passphrase,
            } => SftpSecret::PrivateKey {
                openssh: openssh.clone(),
                passphrase: Some(passphrase.clone()),
            },
        })
    }

    fn observe_host_key(
        &self,
        key: &StorageSessionKey,
        observed: ObservedHostKey,
        decision: HostKeyDecision,
    ) -> Result<(), StorageFailure> {
        if key != &self.key {
            return Err(StorageFailure::Revoked);
        }
        lock(&self.observations).push((observed, decision));
        Ok(())
    }
}

fn fixture_session(
    access: &StorageAccess,
    connection: &str,
    port: u16,
    epoch: u64,
    pin: Option<HostKeyPin>,
    secret: impl Into<FixtureSecret>,
) -> (StorageSessionHandle, Arc<FixtureSource>) {
    let key = StorageSessionKey {
        connection_id: connection.into(),
        connection_revision: format!("sftp-revision-{epoch}"),
        credential_binding: "sftp-password".into(),
        trust_epoch: epoch,
    };
    let source = Arc::new(FixtureSource {
        key: key.clone(),
        secret: secret.into(),
        observations: Mutex::default(),
        acquisitions: AtomicUsize::new(0),
        review_pending: AtomicBool::new(false),
    });
    let endpoint = SftpEndpoint::new("127.0.0.1".into(), port, "browse".into()).unwrap();
    let session = access
        .sftp_session(key, endpoint, pin, source.clone())
        .unwrap();
    (session, source)
}

fn new_scope(access: &StorageAccess, session: StorageSessionHandle) -> RequestScope {
    RequestScope {
        session,
        operation: access
            .begin_operation(session, LIST_DIRECTORY_ENVELOPE, None)
            .unwrap(),
    }
}

fn list_request(scope: RequestScope, path: &str, max_entries: u32) -> ListRequest {
    ListRequest {
        scope,
        directory: RemoteLocator::relative(path.into()).unwrap(),
        max_entries,
        continuation: None,
    }
}

#[tokio::test]
async fn each_handshake_stop_releases_the_owned_socket() {
    for failure in [
        StorageFailure::Canceled,
        StorageFailure::Revoked,
        StorageFailure::Deadline,
    ] {
        assert_stopped_handshake(failure).await;
    }
}

async fn assert_stopped_handshake(expected: StorageFailure) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (accepted, reached) = oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut tcp, _) = listener.accept().await.unwrap();
        accepted.send(()).unwrap();
        let mut bytes = [0; 64];
        while tcp.read(&mut bytes).await.unwrap() != 0 {}
    });
    let access = StorageAccess::new().unwrap();
    let (session, source) =
        fixture_session(&access, "stopped-fixture", port, 0, None, "fixture-only");
    let deadline =
        (expected == StorageFailure::Deadline).then(|| Instant::now() + Duration::from_secs(1));
    let scope = RequestScope {
        session,
        operation: access
            .begin_operation(session, LIST_DIRECTORY_ENVELOPE, deadline)
            .unwrap(),
    };
    let request = access.list(list_request(scope, "data", 4));
    tokio::pin!(request);
    tokio::select! {
        reached = reached => reached.unwrap(),
        reply = &mut request => panic!("operation ended before the fixture accepted it: {reply:?}"),
    }
    match expected {
        StorageFailure::Canceled => access.cancel_operation(scope.operation),
        StorageFailure::Revoked => access.revoke_session(session),
        StorageFailure::Deadline => {}
        _ => unreachable!("unsupported fixture stop"),
    }
    let failure = timeout(Duration::from_secs(3), request)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(failure.reason, expected);
    assert_eq!(failure.usage.sign_ins, 1);
    timeout(Duration::from_secs(3), server)
        .await
        .unwrap()
        .unwrap();
    assert!(lock(&source.observations).is_empty());
}

#[tokio::test]
async fn stopped_operations_cannot_move_ready_socket_bytes_before_connection_cleanup() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = listener.local_addr().unwrap();
    let access = StorageAccess::new().unwrap();
    let (session, _) = fixture_session(
        &access,
        "ready-socket",
        endpoint.port(),
        0,
        None,
        "fixture-only",
    );
    let scope = new_scope(&access, session);
    let operation = access.sessions.operation(scope).unwrap();
    let io = IoContext::new(
        operation,
        CancellationToken::new(),
        Arc::clone(&access.sign_ins),
        None,
    );
    let (tcp, accepted) = tokio::join!(TcpStream::connect(endpoint), listener.accept());
    let (mut peer, _) = accepted.unwrap();
    let control = socket::SocketControl::new();
    let mut stream = socket::BoundedSocket::new(tcp.unwrap(), &io, Arc::clone(&control)).unwrap();
    peer.write_all(b"ready before the operation stops")
        .await
        .unwrap();
    access.cancel_operation(scope.operation);

    // This is the transport before its connection-local drop guard has run.
    assert!(!control.cancellation().is_cancelled());
    assert!(stream.read_u8().await.is_err());
    assert!(stream.write_all(b"must remain unsent").await.is_err());
    assert_eq!(control.failure(), Some(StorageFailure::Canceled));
    assert_eq!(io.usage().wire_bytes, 0);
    let mut bytes = [0; 32];
    assert_eq!(
        peer.try_read(&mut bytes).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert!(
        timeout(Duration::from_millis(20), io.drain_tasks())
            .await
            .is_err()
    );
    drop(stream);
    timeout(Duration::from_secs(1), io.drain_tasks())
        .await
        .unwrap();
}

#[tokio::test]
async fn ssh_cleanup_pauses_between_tickets_and_shares_the_byte_limit_in_both_directions() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = listener.local_addr().unwrap();
    let access = StorageAccess::new().unwrap();
    let (session, _) = fixture_session(
        &access,
        "cleanup-wire",
        endpoint.port(),
        0,
        None,
        "fixture-only",
    );
    let scope = new_scope(&access, session);
    let io = IoContext::new(
        access.sessions.operation(scope).unwrap(),
        CancellationToken::new(),
        Arc::clone(&access.sign_ins),
        None,
    );
    let (tcp, accepted) = tokio::join!(TcpStream::connect(endpoint), listener.accept());
    let (mut peer, _) = accepted.unwrap();
    let control = socket::SocketControl::new();
    let mut stream = socket::BoundedSocket::new(tcp.unwrap(), &io, Arc::clone(&control)).unwrap();
    peer.write_all(b"xy").await.unwrap();
    control.pause_for_cleanup();
    let short = Duration::from_millis(20);
    assert!(timeout(short, stream.read_u8()).await.is_err());
    assert!(
        timeout(short, stream.write_all(b"between tickets"))
            .await
            .is_err()
    );
    assert_eq!(io.usage().wire_bytes, 0);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
    {
        let _ticket = control.cleanup_window(8, deadline).unwrap();
        stream.write_all(b"ab").await.unwrap();
        let mut bytes = [0u8; 2];
        peer.read_exact(&mut bytes).await.unwrap();
        assert_eq!(&bytes, b"ab");
        assert_eq!(stream.read_u8().await.unwrap(), b'x');
    }
    assert!(timeout(short, stream.read_u8()).await.is_err());
    assert!(
        timeout(short, stream.write_all(b"still paused"))
            .await
            .is_err()
    );
    assert_eq!(io.usage().wire_bytes, 3);
    {
        let _ticket = control.cleanup_window(1, deadline).unwrap();
        assert_eq!(stream.read_u8().await.unwrap(), b'y');
        assert!(stream.write_all(b"outside allowance").await.is_err());
    }
    assert_eq!(io.usage().wire_bytes, 4);
    assert_eq!(
        control.failure(),
        Some(StorageFailure::Limit(LimitAxis::WireBytes))
    );
    assert!(control.cancellation().is_cancelled());
    drop(stream);
    io.drain_tasks().await;
    access.finish_operation(scope.operation);
}

#[tokio::test]
async fn an_operation_created_before_lock_cannot_borrow_from_the_drained_session() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let access = StorageAccess::new().unwrap();
    let (session, source) = fixture_session(
        &access,
        "locked-fixture",
        listener.local_addr().unwrap().port(),
        0,
        None,
        "fixture-only",
    );
    let scope = new_scope(&access, session);
    access.set_vault_locked(true);
    access.set_vault_locked(false);
    let preparation = access.prepare_sftp_operation(scope).await.unwrap_err();
    assert_eq!(preparation.reason, StorageFailure::CredentialUnavailable);
    assert_eq!(preparation.usage.physical_attempts, 0);
    let refused = access
        .list(list_request(scope, "data", 4))
        .await
        .unwrap_err();
    assert_eq!(refused.reason, StorageFailure::CredentialUnavailable);
    assert_eq!(source.acquisitions.load(Ordering::Acquire), 0);
    assert_eq!(refused.usage.sign_ins, 0);
    assert_eq!(refused.usage.physical_attempts, 0);
    access.finish_operation(scope.operation);
}

#[tokio::test]
async fn preborrowed_credentials_cannot_connect_after_a_trust_review_appears() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let access = StorageAccess::new().unwrap();
    let (session, source) = fixture_session(
        &access,
        "review-fence",
        listener.local_addr().unwrap().port(),
        0,
        None,
        "fixture-only",
    );
    let scope = new_scope(&access, session);
    access.prepare_sftp_operation(scope).await.unwrap();
    source.review_pending.store(true, Ordering::Release);
    let refused = access
        .list(list_request(scope, "data", 4))
        .await
        .unwrap_err();
    assert_eq!(refused.reason, StorageFailure::TrustChanged);
    assert_eq!(refused.usage.sign_ins, 0);
    assert_eq!(refused.usage.physical_attempts, 0);
    assert_eq!(source.acquisitions.load(Ordering::Acquire), 1);
    assert!(
        timeout(Duration::from_millis(25), listener.accept())
            .await
            .is_err()
    );
    access.finish_operation(scope.operation);
}

#[tokio::test]
#[ignore = "requires the owned loopback OpenSSH fixture from the SFTP harness"]
async fn stock_openssh_directory_operations_pin_trust_and_count_connection_attempts() {
    let address = std::env::var("SB_ADDR").expect("harness loopback address");
    let port = address
        .strip_prefix("127.0.0.1:")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let secrets = std::env::var_os("SB_SECRETS")
        .map(PathBuf::from)
        .expect("fixture secrets folder");
    let password = Zeroizing::new(std::fs::read_to_string(secrets.join("password")).unwrap());
    let access = StorageAccess::new().unwrap();
    let (unpinned, first) =
        fixture_session(&access, "stock-fixture", port, 0, None, password.trim_end());
    let scope = new_scope(&access, unpinned);
    let failure = access
        .list(list_request(scope, "data/nonutf8", 20))
        .await
        .unwrap_err();
    assert_eq!(failure.reason, StorageFailure::TrustChanged);
    assert_eq!(failure.usage.sign_ins, 1);
    let pin = {
        let observed = lock(&first.observations);
        assert_eq!(observed.len(), 1);
        assert_eq!(observed[0].1, HostKeyDecision::FirstContact);
        HostKeyPin::confirm(&observed[0].0)
    };
    access.finish_operation(scope.operation);

    let (pinned, source) = fixture_session(
        &access,
        "stock-fixture",
        port,
        1,
        Some(pin.clone()),
        password.trim_end(),
    );
    let scope = new_scope(&access, pinned);
    access.prepare_sftp_operation(scope).await.unwrap();
    assert_eq!(source.acquisitions.load(Ordering::Acquire), 1);
    assert!(lock(&source.observations).is_empty());
    let reply = access
        .list(list_request(scope, "data/nonutf8", 20))
        .await
        .unwrap();
    assert!(reply.value.partial_limit.is_none());
    assert!(reply.value.continuation.is_none());
    assert!(
        reply
            .value
            .entries
            .iter()
            .any(|entry| entry.name.to_str().is_none())
    );
    assert!(
        reply
            .value
            .entries
            .iter()
            .any(|entry| entry.kind == EntryKind::File)
    );
    assert_eq!(reply.usage.sign_ins, 1);
    assert!(reply.usage.wire_bytes > 0);
    assert_eq!(source.acquisitions.load(Ordering::Acquire), 1);
    assert_eq!(lock(&source.observations)[0].1, HostKeyDecision::Matched);
    let repeated = access
        .list(list_request(scope, "data/nonutf8", 20))
        .await
        .unwrap_err();
    assert_eq!(repeated.reason, StorageFailure::PermissionDenied);
    assert_eq!(repeated.usage.sign_ins, 0);
    access.finish_operation(scope.operation);

    let scope = new_scope(&access, pinned);
    let request = StatRequest {
        scope,
        locator: RemoteLocator::relative(Path::new("data/lookup/regular.txt").into()).unwrap(),
        kind: StatKind::Entry,
    };
    let reply = access.stat(request).await.unwrap();
    assert_eq!(reply.value.kind, EntryKind::File);
    assert!(reply.value.attributes.unwrap().length.is_some());
    assert_eq!(reply.usage.sign_ins, 1);
    access.finish_operation(scope.operation);

    let wrong = HostKeyPin::new(pin.algorithm(), [0; 32]).unwrap();
    let (changed, evidence) = fixture_session(
        &access,
        "stock-fixture",
        port,
        2,
        Some(wrong),
        password.trim_end(),
    );
    let scope = new_scope(&access, changed);
    let failure = access
        .list(list_request(scope, "data/nonutf8", 20))
        .await
        .unwrap_err();
    assert_eq!(failure.reason, StorageFailure::TrustChanged);
    assert_eq!(lock(&evidence.observations)[0].1, HostKeyDecision::Changed);
    access.finish_operation(scope.operation);

    let scope = new_scope(&access, pinned);
    let rejected = access
        .list(list_request(scope, "data", 5))
        .await
        .unwrap_err();
    assert_eq!(
        rejected.reason,
        StorageFailure::Limit(LimitAxis::SignInAttempts)
    );
    assert_eq!(rejected.usage.physical_attempts, 0);
    access.finish_operation(scope.operation);

    let (bounded, _) = fixture_session(
        &access,
        "bounded-fixture",
        port,
        1,
        Some(pin.clone()),
        password.trim_end(),
    );
    let scope = new_scope(&access, bounded);
    let reply = access
        .list(list_request(scope, "data/nonutf8", 1))
        .await
        .unwrap();
    assert_eq!(reply.value.entries.len(), 1);
    assert_eq!(reply.value.partial_limit, Some(LimitAxis::DirectoryEntries));
    assert!(reply.value.continuation.is_none());
    access.finish_operation(scope.operation);

    let openssh = Zeroizing::new(std::fs::read_to_string(secrets.join("id_ed25519")).unwrap());
    let passphrase = Zeroizing::new(std::fs::read_to_string(secrets.join("passphrase")).unwrap());
    assert!(sftp_key_needs_passphrase(&openssh).unwrap());
    let (key_session, _) = fixture_session(
        &access,
        "key-fixture",
        port,
        1,
        Some(pin.clone()),
        FixtureSecret::Key {
            openssh,
            passphrase: Zeroizing::new(passphrase.trim_end().to_owned()),
        },
    );
    let scope = new_scope(&access, key_session);
    let reply = access
        .stat(StatRequest {
            scope,
            locator: RemoteLocator::relative(PathBuf::from("data/nonutf8")).unwrap(),
            kind: StatKind::Entry,
        })
        .await
        .unwrap();
    assert_eq!(reply.value.kind, EntryKind::Directory);
    assert_eq!(reply.usage.sign_ins, 1);
    access.finish_operation(scope.operation);
    let scope = new_scope(&access, key_session);
    let root = access
        .stat(StatRequest {
            scope,
            locator: RemoteLocator::relative(PathBuf::new()).unwrap(),
            kind: StatKind::Entry,
        })
        .await
        .unwrap();
    assert_eq!(root.value.kind, EntryKind::Directory);
    assert!(root.value.attributes.is_none());
    assert_eq!(
        root.usage.logical_requests, 4,
        "INIT, OPENDIR, READDIR, CLOSE"
    );
    access.finish_operation(scope.operation);

    let (ambiguous, _) = fixture_session(
        &access,
        "ambiguous-fixture",
        port,
        1,
        Some(pin),
        password.trim_end(),
    );
    for path in [
        "data/lookup/missing",
        "data/lookup/regular.txt/child",
        "data/lookup/loop/child",
    ] {
        let scope = new_scope(&access, ambiguous);
        let failure = access
            .stat(StatRequest {
                scope,
                locator: RemoteLocator::relative(PathBuf::from(path)).unwrap(),
                kind: StatKind::Entry,
            })
            .await
            .unwrap_err();
        assert_eq!(failure.reason, StorageFailure::PathIndeterminate);
        access.finish_operation(scope.operation);
    }
    let scope = new_scope(&access, ambiguous);
    let failure = access
        .list(list_request(scope, "data/lookup/missing", 5))
        .await
        .unwrap_err();
    assert_eq!(failure.reason, StorageFailure::PathIndeterminate);
    access.finish_operation(scope.operation);

    access.set_vault_locked(true);
    assert_eq!(
        access
            .begin_operation(bounded, LIST_DIRECTORY_ENVELOPE, None)
            .unwrap_err()
            .reason,
        StorageFailure::CredentialUnavailable,
    );
}
