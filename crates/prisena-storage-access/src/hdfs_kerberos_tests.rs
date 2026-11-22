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
    AuthenticationMethod, CallAdmission, EntryKind, IoContext, LIST_DIRECTORY_ENVELOPE, LimitAxis,
    ListRequest, NegotiatedProtection, Protection, RemoteLocator, RequestScope, StatKind,
    StatRequest, StorageAccess, StorageFailure, StorageSessionHandle, StorageSessionKey,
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
    fixture_with_data_node(connection, minimum, record_binding, None)
}

fn fixture_with_data_node(
    connection: &str,
    minimum: MinimumProtectionV2,
    record_binding: &str,
    ports: Option<(u16, u16)>,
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
    let allow = ports.map(|(_, effective)| EndpointInput {
        host: "127.0.0.1",
        port: effective,
    });
    let mapping = ports
        .filter(|(advertised, effective)| advertised != effective)
        .map(
            |(advertised, effective)| prisena_hdfs_contract::DataNodeMappingInputV2 {
                advertised_endpoint: EndpointInput {
                    host: "127.0.0.1",
                    port: advertised,
                },
                connect_endpoint: EndpointInput {
                    host: "127.0.0.1",
                    port: effective,
                },
            },
        );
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
        if ports.is_some() {
            DataNodeAddressModeV2::Hostname
        } else {
            DataNodeAddressModeV2::Ip
        },
        allow.as_ref().map(std::slice::from_ref),
        mapping.as_slice(),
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
        responding_name_node: Some(std::env::var("PRISENA_TEST_NAMENODE_ADDRESS").unwrap()),
        service_principal: Some(SERVICE.to_owned()),
        ticket_encryption_type: Some(ticket_encryption_type),
        name_node,
        data_node: None,
        data_node_cipher: None,
    }
}

fn wrong_client_key(source: &FixtureCredentials) -> Arc<FixtureCredentials> {
    let HdfsAuthenticationV2::Kerberos {
        client_principal, ..
    } = source.configuration.authentication()
    else {
        unreachable!();
    };
    let enctype = expected_protection().ticket_encryption_type.unwrap();
    assert!(matches!(enctype, 18 | 20));
    let mut entry = Vec::new();
    entry.extend_from_slice(&1u16.to_be_bytes());
    for part in [REALM, "client"] {
        entry.extend_from_slice(&(part.len() as u16).to_be_bytes());
        entry.extend_from_slice(part.as_bytes());
    }
    entry.extend_from_slice(&1u32.to_be_bytes());
    entry.extend_from_slice(&0u32.to_be_bytes());
    entry.push(1);
    entry.extend_from_slice(&enctype.to_be_bytes());
    entry.extend_from_slice(&32u16.to_be_bytes());
    entry.extend_from_slice(&[0x31; 32]);
    let mut raw = Zeroizing::new(vec![5, 2]);
    raw.extend_from_slice(&(entry.len() as i32).to_be_bytes());
    raw.extend_from_slice(&entry);
    let payload = NativeHdfsCredential::new(client_principal, raw)
        .unwrap()
        .into_vault_payload()
        .unwrap();
    Arc::new(FixtureCredentials {
        key: source.key.clone(),
        configuration: source.configuration.clone(),
        record_binding: source.record_binding.clone(),
        payload,
        reads: AtomicUsize::new(0),
    })
}

#[tokio::test]
#[ignore = "uses the owned stock Kerberos fixture with the alternate test services provisioned"]
async fn stock_kerberos_nameservice_shares_the_bound_ticket_group() {
    let unavailable = "hdfs/unavailable.prisena.test@PRISENA.TEST";
    check_stock_ticket_group(&[unavailable, SERVICE, SERVICE], 2).await;
    let extra: Vec<_> = (3..=8)
        .map(|index| format!("hdfs/peer-{index}.prisena.test@PRISENA.TEST"))
        .collect();
    let services: Vec<_> = [unavailable, SERVICE]
        .into_iter()
        .chain(extra.iter().map(String::as_str))
        .collect();
    check_stock_ticket_group(&services, 8).await;
}

async fn check_stock_ticket_group(services: &[&str], distinct_services: u64) {
    let (key, singleton, mut source) = fixture(
        "connection.ha",
        MinimumProtectionV2::FollowCluster,
        "binding.fixture",
    );
    let HdfsAuthenticationV2::Kerberos {
        client_principal,
        kdc_endpoints,
    } = singleton.authentication()
    else {
        unreachable!();
    };
    let kdc = &kdc_endpoints[0];
    let live = singleton.name_nodes()[0].endpoint();
    let mut listeners = Vec::new();
    let mut nodes = Vec::new();
    for (index, service) in services.iter().enumerate() {
        let port = if index == 1 {
            live.port()
        } else {
            let reserved = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = reserved.local_addr().unwrap().port();
            listeners.push(reserved);
            port
        };
        nodes.push(NameNodeInputV2 {
            endpoint: EndpointInput {
                host: live.host(),
                port,
            },
            service_principal: Some(service),
        });
    }
    let configuration = HdfsConnectionConfigV2::new(
        HdfsAuthenticationInputV2::Kerberos {
            realm: REALM,
            client_principal: client_principal.as_str(),
            kdc_endpoints: &[EndpointInput {
                host: kdc.host(),
                port: kdc.port(),
            }],
        },
        &nodes,
        MinimumProtectionV2::FollowCluster,
        DataNodeAddressModeV2::Ip,
        None,
        &[],
    )
    .unwrap();
    drop(listeners);
    Arc::get_mut(&mut source).unwrap().configuration = configuration.clone();
    let storage = Arc::new(StorageAccess::new().unwrap());
    storage.install_hdfs_keytab_source(source.clone()).unwrap();
    let candidate = storage
        .check_hdfs_connection(key, &configuration)
        .await
        .unwrap();
    assert_eq!(candidate.reply().value, expected_protection());
    assert_eq!(candidate.reply().usage.sign_ins, 1);
    // One AS sequence with preauthentication, one TGS per service, one NameNode request.
    assert_eq!(
        candidate.reply().usage.logical_requests,
        3 + distinct_services
    );
    assert_eq!(
        candidate.reply().usage.physical_attempts,
        4 + distinct_services
    );
    let session = candidate.promote().unwrap();

    for _ in 0..3 {
        let browse = scope(&storage, session);
        let listed = storage.list(list(browse)).await.unwrap();
        assert_eq!(listed.negotiated_protection, Some(expected_protection()));
        assert_eq!(listed.usage.physical_attempts, 1);
        assert_eq!(listed.usage.sign_ins, 0);
        storage.finish_operation(browse.operation);
    }
    assert_eq!(source.reads.load(Ordering::Relaxed), 1);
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
#[ignore = "requires a managed stock Hadoop Kerberos DataNode fixture"]
async fn stock_protected_storage_ranges_keep_the_original_witness_and_links() {
    use crate::{BoundFile, DataNodeCipher, OPEN_ENVELOPE, ReadRangeRequest};

    let mode = std::env::var("PRISENA_TEST_DATANODE_MODE").unwrap();
    let port = std::env::var("PRISENA_HDFS_FIXTURE_DN_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let path = std::env::var("PRISENA_HDFS_FIXTURE_PATH").unwrap();
    let locator = RemoteLocator::relative(path.strip_prefix('/').unwrap().into()).unwrap();
    let (protection, cipher, rejected_minimum) = match mode.as_str() {
        "token-auth" => (
            Protection::Authentication,
            None,
            Some(MinimumProtectionV2::PrivacyRequired),
        ),
        "token-integrity" => (
            Protection::Integrity,
            None,
            Some(MinimumProtectionV2::PrivacyRequired),
        ),
        "token-privacy" | "key-3des" => {
            (Protection::Privacy, Some(DataNodeCipher::TripleDes), None)
        }
        "token-aes" | "key-aes" => (
            Protection::Privacy,
            Some(DataNodeCipher::AesCtr),
            Some(MinimumProtectionV2::IntegrityRequired),
        ),
        _ => panic!("unexpected fixture mode"),
    };
    let (key, configuration, source) = fixture_with_data_node(
        "protected-read",
        MinimumProtectionV2::FollowCluster,
        "binding.fixture",
        Some((port, port)),
    );
    let storage = StorageAccess::new().unwrap();
    let backend = HdfsBackend::for_kerberos(key.clone(), &configuration, source.clone()).unwrap();
    let session = storage.session(key, || backend).unwrap();
    let operation = storage
        .begin_operation(session, OPEN_ENVELOPE, None)
        .unwrap();
    let scope = RequestScope { session, operation };
    let request = StatRequest {
        scope,
        kind: StatKind::FileWitness,
        locator: locator.clone(),
    };
    let observed = storage.stat(request.clone()).await.unwrap();
    assert_eq!(observed.negotiated_protection, Some(expected_protection()));
    assert_eq!(observed.usage.sign_ins, 1);
    let file = BoundFile {
        locator: locator.clone(),
        witness: observed.value.witness.unwrap(),
    };
    let initial = ReadRangeRequest {
        scope,
        file: file.clone(),
        offset: 65_532,
        length: 8,
    };
    let read = storage.read_range(initial.clone()).await.unwrap();
    let oracle = include_bytes!("../../../test-data/prisena-demo.parquet");
    assert_eq!(read.value.as_bytes(), &oracle[65_532..65_540]);
    assert_eq!(read.usage.sign_ins, 0);
    let mut expected = expected_protection();
    expected.data_node = Some(protection);
    expected.data_node_cipher = cipher;
    assert_eq!(read.negotiated_protection, Some(expected.clone()));
    drop(read);
    storage.set_vault_locked(true);
    assert_eq!(
        storage
            .begin_operation(session, OPEN_ENVELOPE, None)
            .unwrap_err()
            .reason,
        StorageFailure::CredentialUnavailable
    );
    assert_eq!(
        storage.read_range(initial).await.unwrap().value.as_bytes(),
        &oracle[65_532..65_540]
    );
    assert_eq!(
        storage.stat(request).await.unwrap().value.witness,
        Some(file.witness.clone())
    );
    assert_eq!(
        storage.hdfs_operation_protection(scope).unwrap(),
        Some(expected.clone())
    );
    storage.finish_operation(operation);
    assert_eq!(source.reads.load(Ordering::Relaxed), 1);

    tokio::join!(
        protected_storage_read_stops(&locator, port, true),
        protected_storage_read_stops(&locator, port, false),
    );

    if let Some(minimum) = rejected_minimum {
        storage.set_vault_locked(false);
        let (key, configuration, source) = fixture_with_data_node(
            "protected-minimum",
            minimum,
            "binding.fixture",
            Some((port, port)),
        );
        let backend = HdfsBackend::for_kerberos(key.clone(), &configuration, source).unwrap();
        let session = storage.session(key, || backend).unwrap();
        let operation = storage
            .begin_operation(session, OPEN_ENVELOPE, None)
            .unwrap();
        let scope = RequestScope { session, operation };
        let witness = storage
            .stat(StatRequest {
                scope,
                kind: StatKind::FileWitness,
                locator,
            })
            .await
            .unwrap()
            .value
            .witness
            .unwrap();
        let failed = storage
            .read_range(ReadRangeRequest {
                scope,
                file: BoundFile {
                    locator: file.locator,
                    witness,
                },
                offset: 0,
                length: 4,
            })
            .await
            .unwrap_err();
        assert_eq!(
            failed.reason,
            StorageFailure::ProtectionInsufficient(Some(expected))
        );
        assert_eq!(failed.usage.source_bytes, 0);
        storage.finish_operation(operation);
    }
}

async fn protected_storage_read_stops(locator: &RemoteLocator, port: u16, cancel: bool) {
    use std::time::Instant;

    use crate::{BoundFile, OPEN_ENVELOPE, ReadRangeRequest};

    let (proxy_port, held, proxy) = super::tests::hold_stock_data_node_reply(port).await;
    let storage = Arc::new(StorageAccess::new().unwrap());
    let (key, config, source) = fixture_with_data_node(
        "protected-stalled",
        MinimumProtectionV2::FollowCluster,
        "binding.fixture",
        Some((port, proxy_port)),
    );
    let backend = HdfsBackend::for_kerberos(key.clone(), &config, source).unwrap();
    let session = storage.session(key, || backend).unwrap();
    let operation = storage
        .begin_operation(
            session,
            OPEN_ENVELOPE,
            Some(Instant::now() + Duration::from_secs(4)),
        )
        .unwrap();
    let scope = RequestScope { session, operation };
    let witness = storage
        .stat(StatRequest {
            scope,
            kind: StatKind::FileWitness,
            locator: locator.clone(),
        })
        .await
        .unwrap()
        .value
        .witness
        .unwrap();
    let request = ReadRangeRequest {
        scope,
        file: BoundFile {
            locator: locator.clone(),
            witness,
        },
        offset: 0,
        length: 4,
    };
    let reading = {
        let storage = storage.clone();
        tokio::spawn(async move { storage.read_range(request).await })
    };
    tokio::time::timeout(Duration::from_secs(3), held)
        .await
        .unwrap()
        .unwrap();
    let expected = if cancel {
        storage.cancel_operation(operation);
        StorageFailure::Canceled
    } else {
        StorageFailure::Deadline
    };
    let error = tokio::time::timeout(Duration::from_secs(6), reading)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(error.reason, expected);
    assert_eq!(error.usage.source_bytes, 0);
    tokio::time::timeout(Duration::from_secs(3), proxy)
        .await
        .unwrap()
        .unwrap();
    storage.finish_operation(operation);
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

#[tokio::test]
#[ignore = "requires the isolated stock Hadoop Kerberos NameNode fixture"]
async fn auth_paused_drains_the_original_binding_and_explicit_check_recovers_it() {
    let (key, configuration, source) = fixture(
        "connection.paused",
        MinimumProtectionV2::FollowCluster,
        "binding.fixture",
    );
    let storage = Arc::new(StorageAccess::new().unwrap());
    let backend =
        || HdfsBackend::for_kerberos(key.clone(), &configuration, source.clone()).unwrap();
    let active = storage.session(key.clone(), backend).unwrap();
    let admitted = scope(&storage, active);
    assert_eq!(
        storage
            .stat(stat(admitted, StatKind::Entry))
            .await
            .unwrap()
            .usage
            .sign_ins,
        1
    );

    let older_success = storage
        .check_candidate(key.clone(), backend())
        .await
        .unwrap();
    let rejected =
        HdfsBackend::for_kerberos(key.clone(), &configuration, wrong_client_key(&source)).unwrap();
    let mut failure = storage
        .check_candidate(key.clone(), rejected)
        .await
        .err()
        .unwrap();
    let unauthorized = StorageFailure::Unauthorized {
        method_mismatch: false,
    };
    assert_eq!(failure.reason, unauthorized);
    assert!(failure.usage.wire_bytes > 0);
    assert_eq!(storage.session(key.clone(), backend).unwrap(), active);

    // The native owner confirms the rejected Check against its original selection.
    assert!(failure.confirm_hdfs_authentication_rejection());
    assert_eq!(older_success.promote().unwrap_err().reason, unauthorized);
    let draining = storage.list(list(admitted)).await.unwrap();
    assert_eq!(draining.usage.sign_ins, 0);
    assert_eq!(draining.negotiated_protection, Some(expected_protection()));
    assert_eq!(
        storage
            .begin_operation(active, LIST_DIRECTORY_ENVELOPE, None)
            .unwrap_err()
            .reason,
        unauthorized
    );
    storage.finish_operation(admitted.operation);
    assert_eq!(
        storage.session(key.clone(), backend).unwrap_err().reason,
        unauthorized
    );
    let mut same_binding = key.clone();
    same_binding.connection_revision = "revision.other".to_owned();
    same_binding.trust_epoch += 1;
    assert_eq!(
        storage.session(same_binding, backend).unwrap_err().reason,
        unauthorized
    );

    storage.set_vault_locked(true);
    storage.set_vault_locked(false);
    assert_eq!(
        storage.session(key.clone(), backend).unwrap_err().reason,
        unauthorized
    );

    let mut replacement = key.clone();
    replacement.credential_binding = "binding.replacement".to_owned();
    let replacement_source = Arc::new(FixtureCredentials {
        key: replacement.clone(),
        configuration: configuration.clone(),
        record_binding: replacement.credential_binding.clone(),
        payload: source.payload.clone(),
        reads: AtomicUsize::new(0),
    });
    let replacement_backend =
        HdfsBackend::for_kerberos(replacement.clone(), &configuration, replacement_source).unwrap();
    let other = storage
        .session(replacement, || replacement_backend)
        .unwrap();
    let other_scope = scope(&storage, other);
    storage.finish_operation(other_scope.operation);
    assert_eq!(
        storage.session(key.clone(), backend).unwrap_err().reason,
        unauthorized
    );

    let check = storage
        .check_candidate(key.clone(), backend())
        .await
        .unwrap();
    assert_eq!(check.reply().usage.sign_ins, 1);
    let recovered = check.promote().unwrap();
    assert_eq!(storage.session(key.clone(), backend).unwrap(), recovered);
    let browse = scope(&storage, recovered);
    assert_eq!(storage.list(list(browse)).await.unwrap().usage.sign_ins, 0);
    storage.finish_operation(browse.operation);
    assert_eq!(source.reads.load(Ordering::Relaxed), 3);
}

#[tokio::test]
#[ignore = "requires the isolated stock Hadoop Kerberos NameNode fixture"]
async fn an_older_rejected_check_cannot_pause_a_newer_verified_check() {
    let (key, configuration, source) = fixture(
        "connection.ordered",
        MinimumProtectionV2::FollowCluster,
        "binding.fixture",
    );
    let storage = Arc::new(StorageAccess::new().unwrap());
    let bad =
        HdfsBackend::for_kerberos(key.clone(), &configuration, wrong_client_key(&source)).unwrap();
    let mut rejected = storage
        .check_candidate(key.clone(), bad)
        .await
        .err()
        .unwrap();
    assert_eq!(
        rejected.reason,
        StorageFailure::Unauthorized {
            method_mismatch: false
        }
    );
    let good = || HdfsBackend::for_kerberos(key.clone(), &configuration, source.clone()).unwrap();
    let active = storage
        .check_candidate(key.clone(), good())
        .await
        .unwrap()
        .promote()
        .unwrap();
    assert!(!rejected.confirm_hdfs_authentication_rejection());
    assert_eq!(storage.session(key.clone(), good).unwrap(), active);
    let browse = scope(&storage, active);
    assert_eq!(storage.list(list(browse)).await.unwrap().usage.sign_ins, 0);
    storage.finish_operation(browse.operation);
}

#[tokio::test]
#[ignore = "requires the disposable stock fixture keytab"]
async fn an_ordinary_credential_rejection_pauses_before_another_keytab_read() {
    let (key, configuration, source) = fixture(
        "connection.rejected",
        MinimumProtectionV2::FollowCluster,
        "binding.foreign",
    );
    let storage = StorageAccess::new().unwrap();
    let backend =
        || HdfsBackend::for_kerberos(key.clone(), &configuration, source.clone()).unwrap();
    let session = storage.session(key.clone(), backend).unwrap();
    for retire_operation in [true, false] {
        let pending = scope(&storage, session);
        let admission = CallAdmission::default();
        let io = IoContext::new(
            storage.sessions.operation(pending).unwrap(),
            tokio_util::sync::CancellationToken::new(),
            storage.sign_ins.clone(),
            Some(admission.clone()),
        );
        assert!(io.checkpoint().is_ok());
        if retire_operation {
            storage.cancel_operation(pending.operation);
        } else {
            admission.withdraw_before_dispatch();
        }
        assert!(!storage.sessions.pause_hdfs_authentication(
            &key,
            crate::next_id().unwrap(),
            Some(&io)
        ));
        storage.finish_operation(pending.operation);
    }
    assert_eq!(storage.session(key.clone(), backend).unwrap(), session);
    let pending = scope(&storage, session);
    let failure = storage
        .stat(stat(pending, StatKind::Entry))
        .await
        .unwrap_err();
    let unauthorized = StorageFailure::Unauthorized {
        method_mismatch: false,
    };
    assert_eq!(failure.reason, unauthorized);
    assert_eq!(failure.usage.sign_ins, 1);
    assert_eq!(failure.usage.physical_attempts, 0);
    storage.finish_operation(pending.operation);
    assert_eq!(
        storage.session(key.clone(), backend).unwrap_err().reason,
        unauthorized
    );
    assert_eq!(source.reads.load(Ordering::Relaxed), 1);
}
