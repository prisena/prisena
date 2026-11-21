use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use prisena_hdfs_auth::NativeHdfsCredential;
use prisena_hdfs_contract::{
    DataNodeAddressModeV2, EndpointInput, HdfsAuthenticationInputV2, HdfsAuthenticationV2,
    HdfsConnectionConfigV2, MinimumProtectionV2, NameNodeInputV2,
};
use zeroize::Zeroizing;

use super::{HdfsBackend, HdfsKeytabSource, HdfsVaultKeytab};
use crate::{
    AuthenticationMethod, EntryKind, LIST_DIRECTORY_ENVELOPE, LimitAxis, ListRequest,
    NegotiatedProtection, Protection, RemoteLocator, RequestScope, StatKind, StatRequest,
    StorageAccess, StorageFailure, StorageSessionHandle, StorageSessionKey,
};

const REALM: &str = "PRISENA.TEST";
const CLIENT: &str = "client@PRISENA.TEST";
const SERVICE: &str = "hdfs/namenode.prisena.test@PRISENA.TEST";

struct FixtureCredentials {
    key: StorageSessionKey,
    configuration: HdfsConnectionConfigV2,
    record_binding: String,
    payload: Zeroizing<Vec<u8>>,
    reads: AtomicUsize,
}

impl HdfsKeytabSource for FixtureCredentials {
    fn read_keytab(
        &self,
        key: &StorageSessionKey,
        configuration: &HdfsConnectionConfigV2,
    ) -> Result<HdfsVaultKeytab, StorageFailure> {
        assert_eq!(key, &self.key);
        assert_eq!(configuration, &self.configuration);
        self.reads.fetch_add(1, Ordering::Relaxed);
        Ok(HdfsVaultKeytab {
            binding_id: self.record_binding.clone(),
            payload: self.payload.clone(),
        })
    }
}

struct HeldKeytabSource {
    fixture: Arc<FixtureCredentials>,
    entered: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl HeldKeytabSource {
    fn new(
        fixture: Arc<FixtureCredentials>,
    ) -> (
        Arc<Self>,
        tokio::sync::oneshot::Receiver<()>,
        mpsc::Sender<()>,
    ) {
        let (entered, wait_for_lookup) = tokio::sync::oneshot::channel();
        let (release_lookup, release) = mpsc::channel();
        let source = Arc::new(Self {
            fixture,
            entered: Mutex::new(Some(entered)),
            release: Mutex::new(release),
        });
        (source, wait_for_lookup, release_lookup)
    }
}

impl HdfsKeytabSource for HeldKeytabSource {
    fn read_keytab(
        &self,
        key: &StorageSessionKey,
        configuration: &HdfsConnectionConfigV2,
    ) -> Result<HdfsVaultKeytab, StorageFailure> {
        self.entered
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .send(())
            .unwrap();
        self.release.lock().unwrap().recv().unwrap();
        self.fixture.read_keytab(key, configuration)
    }
}

fn fixture(
    connection: &str,
    minimum: MinimumProtectionV2,
    record_binding: &str,
) -> (
    StorageSessionKey,
    HdfsConnectionConfigV2,
    Arc<FixtureCredentials>,
) {
    let kdc: SocketAddr = std::env::var("PRISENA_TEST_KDC_ADDRESS")
        .unwrap()
        .parse()
        .unwrap();
    let node: SocketAddr = std::env::var("PRISENA_TEST_NAMENODE_ADDRESS")
        .unwrap()
        .parse()
        .unwrap();
    assert!(kdc.ip().is_loopback() && node.ip().is_loopback());
    let configuration = HdfsConnectionConfigV2::new(
        HdfsAuthenticationInputV2::Kerberos {
            realm: REALM,
            client_principal: CLIENT,
            kdc_endpoints: &[EndpointInput {
                host: &kdc.ip().to_string(),
                port: kdc.port(),
            }],
        },
        &[NameNodeInputV2 {
            endpoint: EndpointInput {
                host: &node.ip().to_string(),
                port: node.port(),
            },
            service_principal: Some(SERVICE),
        }],
        minimum,
        DataNodeAddressModeV2::Ip,
        None,
        &[],
    )
    .unwrap();
    let HdfsAuthenticationV2::Kerberos {
        client_principal, ..
    } = configuration.authentication()
    else {
        unreachable!();
    };
    let directory = PathBuf::from(std::env::var_os("PRISENA_TEST_KDC_KEYTABS").unwrap());
    let raw = Zeroizing::new(std::fs::read(directory.join("client.keytab")).unwrap());
    let payload = NativeHdfsCredential::new(client_principal, raw)
        .unwrap()
        .into_vault_payload()
        .unwrap();
    let key = StorageSessionKey {
        connection_id: connection.to_owned(),
        connection_revision: "revision.fixture".to_owned(),
        credential_binding: "binding.fixture".to_owned(),
        trust_epoch: 2,
    };
    let source = Arc::new(FixtureCredentials {
        key: key.clone(),
        configuration: configuration.clone(),
        record_binding: record_binding.to_owned(),
        payload,
        reads: AtomicUsize::new(0),
    });
    (key, configuration, source)
}

fn scope(storage: &StorageAccess, session: StorageSessionHandle) -> RequestScope {
    RequestScope {
        session,
        operation: storage
            .begin_operation(session, LIST_DIRECTORY_ENVELOPE, None)
            .unwrap(),
    }
}

fn stat(scope: RequestScope, kind: StatKind) -> StatRequest {
    StatRequest {
        scope,
        kind,
        locator: RemoteLocator::relative(PathBuf::new()).unwrap(),
    }
}

fn list(scope: RequestScope) -> ListRequest {
    ListRequest {
        scope,
        directory: RemoteLocator::relative(PathBuf::new()).unwrap(),
        max_entries: 10,
        continuation: None,
    }
}

fn expected_protection() -> NegotiatedProtection {
    let name_node = match std::env::var("PRISENA_TEST_NAMENODE_PROTECTION")
        .unwrap()
        .as_str()
    {
        "authentication" => Protection::Authentication,
        "integrity" => Protection::Integrity,
        "privacy" => Protection::Privacy,
        other => panic!("unknown fixture protection {other}"),
    };
    let ticket_encryption_type = std::env::var("PRISENA_TEST_NAMENODE_TICKET_ENCTYPE")
        .unwrap()
        .parse()
        .unwrap();
    NegotiatedProtection {
        authentication: AuthenticationMethod::Kerberos,
        service_principal: Some(SERVICE.to_owned()),
        ticket_encryption_type: Some(ticket_encryption_type),
        name_node,
        data_node: None,
        data_node_cipher: None,
    }
}

#[tokio::test]
#[ignore = "requires the isolated stock Hadoop Kerberos NameNode fixture"]
async fn stock_kerberos_sessions_reuse_refresh_and_drain_at_the_host_boundary() {
    let expected = expected_protection();
    let (key, configuration, source) = fixture(
        "connection.fixture",
        MinimumProtectionV2::FollowCluster,
        "binding.fixture",
    );
    let storage = Arc::new(StorageAccess::new().unwrap());

    let (wrong_key, wrong_configuration, wrong) = fixture(
        "connection.wrong",
        MinimumProtectionV2::FollowCluster,
        "binding.foreign",
    );
    let mismatch =
        HdfsBackend::for_kerberos(wrong_key.clone(), &wrong_configuration, wrong.clone()).unwrap();
    let failure = storage
        .check_candidate(wrong_key, mismatch)
        .await
        .err()
        .unwrap();
    assert_eq!(
        failure.reason,
        StorageFailure::Unauthorized {
            method_mismatch: false
        }
    );
    assert_eq!(failure.usage.sign_ins, 1);
    assert_eq!(failure.usage.physical_attempts, 0);
    assert_eq!(wrong.reads.load(Ordering::Relaxed), 1);

    let backend =
        || HdfsBackend::for_kerberos(key.clone(), &configuration, source.clone()).unwrap();
    let session = storage.session(key.clone(), backend).unwrap();
    let first = scope(&storage, session);
    let second = scope(&storage, session);
    let (first_reply, second_reply) = tokio::join!(
        storage.stat(stat(first, StatKind::Entry)),
        storage.stat(stat(second, StatKind::Entry))
    );
    let first_reply = first_reply.unwrap();
    let second_reply = second_reply.unwrap();
    assert_eq!(first_reply.usage.sign_ins + second_reply.usage.sign_ins, 1);
    assert_eq!(source.reads.load(Ordering::Relaxed), 1);
    for reply in [first_reply, second_reply] {
        assert_eq!(reply.value.kind, EntryKind::Directory);
        assert_eq!(reply.negotiated_protection.as_ref(), Some(&expected));
    }
    for used in [first, second] {
        storage.finish_operation(used.operation);
    }

    for _ in 0..20 {
        let browse = scope(&storage, session);
        let reply = storage.list(list(browse)).await.unwrap();
        assert_eq!(reply.usage.sign_ins, 0);
        assert_eq!(reply.negotiated_protection.as_ref(), Some(&expected));
        storage.finish_operation(browse.operation);
    }
    assert_eq!(source.reads.load(Ordering::Relaxed), 1);

    let check = storage
        .check_candidate(key.clone(), backend())
        .await
        .unwrap();
    assert_eq!(check.reply().usage.sign_ins, 1);
    assert_eq!(check.reply().value, expected);
    let active = check.promote().unwrap();
    assert_ne!(active, session);
    let admitted = scope(&storage, active);
    assert_eq!(
        storage
            .stat(stat(admitted, StatKind::Entry))
            .await
            .unwrap()
            .usage
            .sign_ins,
        0
    );
    storage.set_vault_locked(true);
    assert_eq!(
        storage
            .begin_operation(active, LIST_DIRECTORY_ENVELOPE, None)
            .unwrap_err()
            .reason,
        StorageFailure::CredentialUnavailable
    );
    let draining = storage.list(list(admitted)).await.unwrap();
    assert_eq!(draining.usage.sign_ins, 0);
    assert_eq!(draining.negotiated_protection.as_ref(), Some(&expected));
    storage.finish_operation(admitted.operation);
    assert_eq!(source.reads.load(Ordering::Relaxed), 2);

    storage.set_vault_locked(false);
    let reopened = storage.session(key.clone(), backend).unwrap();
    assert_ne!(reopened, active);
    let file = scope(&storage, reopened);
    let refused = storage
        .stat(stat(file, StatKind::FileWitness))
        .await
        .unwrap_err();
    assert_eq!(refused.reason, StorageFailure::UnsupportedDataProtection);
    assert_eq!(refused.usage.sign_ins, 0);
    storage.finish_operation(file.operation);
    let browse = scope(&storage, reopened);
    assert_eq!(
        storage
            .stat(stat(browse, StatKind::Entry))
            .await
            .unwrap()
            .usage
            .sign_ins,
        1
    );
    storage.finish_operation(browse.operation);
    assert_eq!(source.reads.load(Ordering::Relaxed), 3);

    let fourth = storage
        .check_candidate(key.clone(), backend())
        .await
        .unwrap();
    assert_eq!(fourth.reply().usage.sign_ins, 1);
    drop(fourth);
    let throttled = storage
        .check_candidate(key.clone(), backend())
        .await
        .err()
        .unwrap();
    assert_eq!(
        throttled.reason,
        StorageFailure::Limit(LimitAxis::SignInAttempts)
    );
}

#[tokio::test]
#[ignore = "requires the stock Hadoop fixture and five-second KDC tickets"]
async fn later_storage_operations_renew_without_extending_pinned_tickets() {
    let (key, configuration, source) = fixture(
        "connection.expiry",
        MinimumProtectionV2::FollowCluster,
        "binding.fixture",
    );
    let storage = StorageAccess::new().unwrap();
    let backend = HdfsBackend::for_kerberos(key.clone(), &configuration, source.clone()).unwrap();
    let session = storage.session(key, || backend).unwrap();
    let admitted = scope(&storage, session);
    assert_eq!(
        storage
            .stat(stat(admitted, StatKind::Entry))
            .await
            .unwrap()
            .usage
            .sign_ins,
        1
    );
    tokio::time::sleep(Duration::from_secs(6)).await;
    let later = scope(&storage, session);
    let renewed = storage.stat(stat(later, StatKind::Entry)).await.unwrap();
    assert_eq!(renewed.usage.sign_ins, 1);
    assert_eq!(renewed.negotiated_protection, Some(expected_protection()));
    let expired = storage
        .stat(stat(admitted, StatKind::Entry))
        .await
        .unwrap_err();
    assert_eq!(expired.reason, StorageFailure::CredentialExpired);
    assert_eq!(expired.usage.sign_ins, 0);
    assert_eq!(source.reads.load(Ordering::Relaxed), 2);
    storage.finish_operation(admitted.operation);
    storage.finish_operation(later.operation);
}

#[tokio::test]
#[ignore = "requires the isolated stock Hadoop Kerberos NameNode fixture"]
async fn locking_during_vault_lookup_fences_the_pending_kerberos_exchange() {
    let (key, configuration, fixture) = fixture(
        "connection.pending",
        MinimumProtectionV2::FollowCluster,
        "binding.fixture",
    );
    let (source, wait_for_lookup, release_lookup) = HeldKeytabSource::new(fixture.clone());
    let storage = Arc::new(StorageAccess::new().unwrap());
    let backend = HdfsBackend::for_kerberos(key.clone(), &configuration, source).unwrap();
    let checking = storage.clone();
    let check_key = key.clone();
    let task = tokio::spawn(async move { checking.check_candidate(check_key, backend).await });
    tokio::time::timeout(Duration::from_secs(3), wait_for_lookup)
        .await
        .unwrap()
        .unwrap();
    storage.set_vault_locked(true);
    storage.set_vault_locked(false);

    let start_waiter = || {
        let (source, wait_for_lookup, release_lookup) = HeldKeytabSource::new(fixture.clone());
        let backend = HdfsBackend::for_kerberos(key.clone(), &configuration, source).unwrap();
        let session = storage.session(key.clone(), || backend).unwrap();
        let pending = scope(&storage, session);
        let waiting = storage.clone();
        let task = tokio::spawn(async move { waiting.stat(stat(pending, StatKind::Entry)).await });
        (task, pending, wait_for_lookup, release_lookup)
    };
    let (queued, queued_scope, mut queued_lookup, _queued_release) = start_waiter();
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut queued_lookup)
            .await
            .is_err()
    );
    storage.set_vault_locked(true);
    let refused = tokio::time::timeout(Duration::from_secs(2), queued)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.reason, StorageFailure::CredentialUnavailable);
    assert_eq!(refused.usage.sign_ins, 0);
    storage.finish_operation(queued_scope.operation);

    storage.set_vault_locked(false);
    let (next, next_scope, mut next_lookup, next_release) = start_waiter();
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut next_lookup)
            .await
            .is_err()
    );
    release_lookup.send(()).unwrap();
    let stopped = task.await.unwrap().err().unwrap();
    assert_eq!(stopped.reason, StorageFailure::CredentialUnavailable);
    assert_eq!(stopped.usage.sign_ins, 1);
    assert_eq!(stopped.usage.physical_attempts, 0);
    assert_eq!(stopped.usage.wire_bytes, 0);
    tokio::time::timeout(Duration::from_secs(3), next_lookup)
        .await
        .unwrap()
        .unwrap();
    next_release.send(()).unwrap();
    let live = next.await.unwrap().unwrap();
    assert_eq!(live.usage.sign_ins, 1);
    assert_eq!(live.negotiated_protection, Some(expected_protection()));
    storage.finish_operation(next_scope.operation);
}
