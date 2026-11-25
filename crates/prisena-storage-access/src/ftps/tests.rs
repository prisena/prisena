use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

use crate::{EntryKind, FtpsFailure, LIST_DIRECTORY_ENVELOPE, lock};

use super::*;

mod browse;
mod capture;

async fn expect_command(socket: &mut BufReader<impl AsyncRead + Unpin>, command: &str) {
    let mut line = String::new();
    socket.read_line(&mut line).await.unwrap();
    assert_eq!(line, command);
}

async fn reply(socket: &mut BufReader<impl AsyncRead + AsyncWrite + Unpin>, response: &[u8]) {
    socket.get_mut().write_all(response).await.unwrap();
}

struct FixtureSource {
    key: StorageSessionKey,
    pin: Option<[u8; 32]>,
    password: Zeroizing<String>,
    borrowed: AtomicUsize,
    observed: Mutex<Vec<(ObservedCertificate, CertificateDecision)>>,
}

impl FtpsBindingSource for FixtureSource {
    fn authorize_connect(
        &self,
        key: &StorageSessionKey,
        pin: Option<[u8; 32]>,
    ) -> Result<(), StorageFailure> {
        if key != &self.key || pin != self.pin {
            return Err(StorageFailure::Revoked);
        }
        Ok(())
    }

    fn acquire(&self, key: &StorageSessionKey) -> Result<FtpsPassword, StorageFailure> {
        self.borrowed.fetch_add(1, Ordering::AcqRel);
        self.authorize_connect(key, self.pin)?;
        FtpsPassword::new(
            self.password.clone(),
            self.pin.ok_or(StorageFailure::CredentialUnavailable)?,
        )
    }

    fn observe_certificate(
        &self,
        key: &StorageSessionKey,
        certificate: ObservedCertificate,
        decision: CertificateDecision,
    ) -> Result<(), StorageFailure> {
        self.authorize_connect(key, self.pin)?;
        lock(&self.observed).push((certificate, decision));
        Ok(())
    }
}

fn source(
    connection_id: &str,
    trust_epoch: u64,
    pin: Option<[u8; 32]>,
    password: &str,
) -> Arc<FixtureSource> {
    Arc::new(FixtureSource {
        key: StorageSessionKey {
            connection_id: connection_id.into(),
            connection_revision: "ftps-fixture-revision".into(),
            credential_binding: "ftps-fixture-binding".into(),
            trust_epoch,
        },
        pin,
        password: Zeroizing::new(password.to_owned()),
        borrowed: AtomicUsize::new(0),
        observed: Mutex::default(),
    })
}

fn scope(
    access: &StorageAccess,
    endpoint: &FtpsEndpoint,
    source: Arc<FixtureSource>,
) -> RequestScope {
    let session = access
        .ftps_session(source.key.clone(), endpoint.clone(), source.pin, source)
        .unwrap();
    RequestScope {
        session,
        operation: access
            .begin_operation(session, LIST_DIRECTORY_ENVELOPE, None)
            .unwrap(),
    }
}

fn list(scope: RequestScope, path: &str, entries: u32) -> ListRequest {
    ListRequest {
        scope,
        directory: RemoteLocator::relative(path.into()).unwrap(),
        max_entries: entries,
        continuation: None,
    }
}

#[tokio::test]
async fn explicit_tls_refusal_never_sends_an_unprotected_sign_in() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = FtpsEndpoint::new(
        "127.0.0.1".into(),
        listener.local_addr().unwrap().port(),
        "fixture".into(),
        FtpsMode::Explicit,
    )
    .unwrap();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        stream.write_all(b"220 Fixture ready\r\n").await.unwrap();
        let mut command = [0u8; 10];
        stream.read_exact(&mut command).await.unwrap();
        assert_eq!(&command, b"AUTH TLS\r\n");
        stream
            .write_all(b"502 AUTH TLS unavailable\r\n")
            .await
            .unwrap();
        let mut buffer = [0u8; 1];
        assert_eq!(stream.read(&mut buffer).await.unwrap(), 0);
    });
    let access = StorageAccess::new().unwrap();
    access.set_vault_locked(true);
    let credentials = source("tls-refusal", 0, None, "fixture-only");
    let scope = scope(&access, &endpoint, Arc::clone(&credentials));
    let refusal = access.list(list(scope, "data", 4)).await.unwrap_err();
    assert_eq!(
        refusal.reason,
        StorageFailure::Ftps(FtpsFailure::TlsRefused)
    );
    assert_eq!(refusal.usage.sign_ins, 1);
    assert_eq!(refusal.usage.logical_requests, 1);
    assert_eq!(credentials.borrowed.load(Ordering::Acquire), 0);
    assert!(lock(&credentials.observed).is_empty());
    tokio::time::timeout(Duration::from_secs(2), server)
        .await
        .unwrap()
        .unwrap();
    access.finish_operation(scope.operation);
}

#[tokio::test]
async fn a_retired_idle_ftps_handle_keeps_its_admission_policy() {
    let access = StorageAccess::new().unwrap();
    let endpoint =
        FtpsEndpoint::new("127.0.0.1".into(), 21, "fixture".into(), FtpsMode::Explicit).unwrap();
    let pinned = source("ftps-idle-lock", 1, Some([1; 32]), "fixture-only");
    let session = access
        .ftps_session(pinned.key.clone(), endpoint, pinned.pin, pinned)
        .unwrap();
    access.set_vault_locked(true);
    tokio::time::timeout(Duration::from_secs(2), async {
        while access.session_key(session).is_ok() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let locked = access
        .begin_operation(session, LIST_DIRECTORY_ENVELOPE, None)
        .unwrap_err();
    assert_eq!(
        locked.reason,
        StorageFailure::Ftps(FtpsFailure::VaultLocked)
    );
    access.set_vault_locked(false);
    let stale = access
        .begin_operation(session, LIST_DIRECTORY_ENVELOPE, None)
        .unwrap_err();
    assert_eq!(stale.reason, StorageFailure::Revoked);
}

#[tokio::test]
async fn a_pinned_operation_keeps_its_actual_vault_lock_drain_cause() {
    let access = StorageAccess::new().unwrap();
    let endpoint =
        FtpsEndpoint::new("127.0.0.1".into(), 21, "fixture".into(), FtpsMode::Explicit).unwrap();
    let pinned = source("ftps-actual-lock", 1, Some([1; 32]), "fixture-only");
    let operation = scope(&access, &endpoint, Arc::clone(&pinned));
    access.set_vault_locked(true);
    access.set_vault_locked(false);
    let error = access.prepare_ftps_operation(operation).await.unwrap_err();
    assert_eq!(error.reason, StorageFailure::Ftps(FtpsFailure::VaultLocked));
    assert_eq!(pinned.borrowed.load(Ordering::Acquire), 0);
    access.finish_operation(operation.operation);

    let operation = scope(&access, &endpoint, Arc::clone(&pinned));
    access.drain_session(operation.session);
    let error = access.prepare_ftps_operation(operation).await.unwrap_err();
    assert_eq!(error.reason, StorageFailure::CredentialUnavailable);
    assert_eq!(pinned.borrowed.load(Ordering::Acquire), 0);
    access.finish_operation(operation.operation);
}

#[tokio::test]
async fn ftps_operations_share_two_slots_across_sessions_of_the_same_binding() {
    let access = StorageAccess::new().unwrap();
    let endpoint =
        FtpsEndpoint::new("127.0.0.1".into(), 21, "fixture".into(), FtpsMode::Explicit).unwrap();
    let old = scope(
        &access,
        &endpoint,
        source("ftps-two-slots", 1, Some([1; 32]), "fixture"),
    );
    access.drain_session(old.session);
    let pinned = source("ftps-two-slots", 2, Some([2; 32]), "fixture");
    let new = scope(&access, &endpoint, pinned);
    assert_ne!(old.session, new.session);
    assert_eq!(
        access
            .begin_operation(new.session, LIST_DIRECTORY_ENVELOPE, None)
            .unwrap_err()
            .reason,
        StorageFailure::Limit(LimitAxis::ProcessQueue),
    );
    access.finish_operation(old.operation);
    let available = access
        .begin_operation(new.session, LIST_DIRECTORY_ENVELOPE, None)
        .unwrap();
    access.finish_operation(new.operation);
    access.finish_operation(available);
}

#[tokio::test]
async fn stopping_a_held_tls_handshake_closes_the_original_connection() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = FtpsEndpoint::new(
        "127.0.0.1".into(),
        listener.local_addr().unwrap().port(),
        "fixture".into(),
        FtpsMode::Explicit,
    )
    .unwrap();
    let (started, reached) = oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        stream.write_all(b"220 Fixture ready\r\n").await.unwrap();
        let mut command = [0u8; 10];
        stream.read_exact(&mut command).await.unwrap();
        assert_eq!(&command, b"AUTH TLS\r\n");
        stream
            .write_all(b"234 Continue with TLS\r\n")
            .await
            .unwrap();
        let mut buffer = [0u8; 512];
        assert!(stream.read(&mut buffer).await.unwrap() > 0);
        assert_eq!(buffer[0], 22, "first bytes must be a TLS handshake record");
        started.send(()).unwrap();
        while stream.read(&mut buffer).await.unwrap() != 0 {}
    });

    let access = StorageAccess::new().unwrap();
    let credentials = source("held-ftps", 0, None, "fixture-only");
    let scope = scope(&access, &endpoint, Arc::clone(&credentials));
    let call = access.list(list(scope, "small", 64));
    tokio::pin!(call);
    tokio::select! {
        reached = reached => reached.unwrap(),
        early = &mut call => panic!("fixture did not reach TLS: {early:?}"),
    }
    access.cancel_operation(scope.operation);
    let refusal = tokio::time::timeout(Duration::from_secs(2), call)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(refusal.reason, StorageFailure::Canceled);
    assert_eq!(credentials.borrowed.load(Ordering::Acquire), 0);
    assert_eq!(refusal.usage.logical_requests, 1);
    tokio::time::timeout(Duration::from_secs(2), server)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
#[ignore = "requires a server owned by the FTPS fixture"]
async fn stock_ftps_checks_its_certificate_before_borrowing_and_lists_only_mlsd() {
    let port = std::env::var("PRISENA_FTPS_TEST_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let mode = match std::env::var("PRISENA_FTPS_TEST_MODE").unwrap().as_str() {
        "explicit" => FtpsMode::Explicit,
        "implicit" => FtpsMode::Implicit,
        _ => panic!("fixture TLS mode"),
    };
    let supports_mlsd = std::env::var("PRISENA_FTPS_TEST_MLSD").unwrap() == "yes";
    let password_path = PathBuf::from(std::env::var_os("PRISENA_FTPS_TEST_PASSWORD_FILE").unwrap());
    let password = Zeroizing::new(std::fs::read_to_string(password_path).unwrap());
    let password = password.trim_end_matches(['\r', '\n']);
    let endpoint = FtpsEndpoint::new("127.0.0.1".into(), port, "spike".into(), mode).unwrap();
    let access = StorageAccess::new().unwrap();
    access.set_vault_locked(true);
    let first = source("stock-ftps", 0, None, password);
    let operation = scope(&access, &endpoint, Arc::clone(&first));
    access.prepare_ftps_operation(operation).await.unwrap();
    let refuse = access.list(list(operation, "small", 64)).await.unwrap_err();
    assert_eq!(refuse.reason, StorageFailure::TrustChanged);
    assert_eq!(refuse.usage.sign_ins, 1);
    assert_eq!(first.borrowed.load(Ordering::Acquire), 0);
    let pin = {
        let observed = lock(&first.observed);
        assert_eq!(observed.len(), 1);
        assert_eq!(observed[0].1, CertificateDecision::FirstContact);
        observed[0].0.sha256
    };
    access.finish_operation(operation.operation);

    let pinned = source("stock-ftps", 1, Some(pin), password);
    let locked = access
        .ftps_session(
            pinned.key.clone(),
            endpoint.clone(),
            pinned.pin,
            pinned.clone(),
        )
        .unwrap_err();
    assert_eq!(
        locked.reason,
        StorageFailure::Ftps(FtpsFailure::VaultLocked)
    );
    access.set_vault_locked(false);
    let operation = scope(&access, &endpoint, Arc::clone(&pinned));
    access.prepare_ftps_operation(operation).await.unwrap();
    let result = access.list(list(operation, "small", 64)).await;
    if supports_mlsd {
        let listing = result.unwrap();
        assert_eq!(listing.usage.sign_ins, 1);
        assert!(listing.usage.wire_bytes > 0);
        assert_eq!(listing.value.partial_limit, None);
        assert!(
            listing
                .value
                .entries
                .iter()
                .any(|row| row.kind == EntryKind::File)
        );
        assert!(
            listing
                .value
                .entries
                .iter()
                .any(|row| row.kind == EntryKind::Directory)
        );
        assert!(
            listing
                .value
                .entries
                .iter()
                .any(|row| row.name.as_bytes() == b"latin1-\xe9.bin")
        );
    } else {
        assert_eq!(
            result.unwrap_err().reason,
            StorageFailure::Ftps(FtpsFailure::MachineListingUnavailable)
        );
    }
    assert_eq!(pinned.borrowed.load(Ordering::Acquire), 1);
    assert_eq!(lock(&pinned.observed).len(), 1);
    assert_eq!(lock(&pinned.observed)[0].1, CertificateDecision::Matched);
    access.finish_operation(operation.operation);

    if supports_mlsd {
        let operation = scope(&access, &endpoint, Arc::clone(&pinned));
        let named = access
            .stat(StatRequest {
                scope: operation,
                locator: RemoteLocator::relative("small".into()).unwrap(),
                kind: StatKind::Entry,
            })
            .await
            .unwrap();
        assert_eq!(named.value.kind, EntryKind::Directory);
        access.finish_operation(operation.operation);
    }

    let changed = source("stock-ftps", 2, Some([0; 32]), password);
    let operation = scope(&access, &endpoint, Arc::clone(&changed));
    let refusal = access.list(list(operation, "small", 64)).await.unwrap_err();
    assert_eq!(refusal.reason, StorageFailure::TrustChanged);
    assert_eq!(lock(&changed.observed)[0].1, CertificateDecision::Changed);
    access.finish_operation(operation.operation);

    if supports_mlsd {
        let probe = source("stock-ftps-path-refused", 1, Some(pin), password);
        let operation = scope(&access, &endpoint, probe);
        let refusal = access
            .list(list(operation, "locked", 64))
            .await
            .unwrap_err();
        assert_eq!(refusal.reason, StorageFailure::PathIndeterminate);
        access.finish_operation(operation.operation);
    }

    match std::env::var("PRISENA_FTPS_TEST_SERVER").unwrap().as_str() {
        "pure-ftpd" => {
            let operation = scope(
                &access,
                &endpoint,
                source("stock-ftps-truncation", 1, Some(pin), password),
            );
            let listing = access.list(list(operation, "n100k", 5000)).await.unwrap();
            assert!(listing.value.ftps.unwrap().reported_truncation);
            assert_eq!(listing.value.partial_limit, None);
            assert_eq!(listing.value.inspected_entries, 2000);
            assert_eq!(
                listing.value.entries.len(),
                1998,
                "exclude the two self references"
            );
            access.finish_operation(operation.operation);
        }
        "pure-ftpd-raised" => {
            let operation = scope(
                &access,
                &endpoint,
                source("stock-ftps-bounded", 1, Some(pin), password),
            );
            let listing = access.list(list(operation, "n100k", 12)).await.unwrap();
            assert_eq!(listing.value.entries.len(), 12);
            assert_eq!(
                listing.value.partial_limit,
                Some(LimitAxis::DirectoryEntries)
            );
            access.finish_operation(operation.operation);
        }
        _ => {}
    }
}
