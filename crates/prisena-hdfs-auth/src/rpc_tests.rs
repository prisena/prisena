use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use prisena_hdfs_contract::{
    DataNodeAddressModeV2, EndpointInput, HdfsAbsolutePath, HdfsAuthenticationInputV2,
    HdfsConnectionConfigV2, MinimumProtectionV2, NameNodeInputV2,
};
use prisena_hdfs_nn::{
    ByteReservation, Cancellation, EntryKind, Failure, KerberosNameNodeFacts, NameNodeClient,
    NameNodeObservation, NameNodeProtection, Operation, OperationLimits, OperationScope,
    ProtocolBudget, ProtocolBytes,
};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};

use crate::{BoundKeytab, acquire};

const REALM: &str = "PRISENA.TEST";
const CLIENT: &str = "client@PRISENA.TEST";
const SERVICE: &str = "hdfs/namenode.prisena.test@PRISENA.TEST";

fn config(
    kdc: SocketAddr,
    node: SocketAddr,
    minimum: MinimumProtectionV2,
) -> HdfsConnectionConfigV2 {
    config_with_nodes(kdc, &[name_node(node, SERVICE)], minimum)
}

fn name_node(node: SocketAddr, service: &str) -> NameNodeInputV2<'_> {
    NameNodeInputV2 {
        endpoint: EndpointInput {
            host: "127.0.0.1",
            port: node.port(),
        },
        service_principal: Some(service),
    }
}

fn config_with_nodes(
    kdc: SocketAddr,
    nodes: &[NameNodeInputV2<'_>],
    minimum: MinimumProtectionV2,
) -> HdfsConnectionConfigV2 {
    HdfsConnectionConfigV2::new(
        HdfsAuthenticationInputV2::Kerberos {
            realm: REALM,
            client_principal: CLIENT,
            kdc_endpoints: &[EndpointInput {
                host: "127.0.0.1",
                port: kdc.port(),
            }],
        },
        nodes,
        minimum,
        DataNodeAddressModeV2::Ip,
        None,
        &[],
    )
    .unwrap()
}

fn operation(cancellation: Cancellation) -> Operation {
    Operation::new(
        OperationLimits {
            deadline: Instant::now() + Duration::from_secs(15),
            logical_requests: 12,
            physical_attempts: 24,
            source_bytes: 0,
            wire_bytes: 8 * 1024 * 1024,
        },
        cancellation,
    )
}

struct FixtureAllowance;

impl ByteReservation for FixtureAllowance {
    fn consumed(&mut self, _: u64) -> Result<(), Failure> {
        Ok(())
    }
}

impl ProtocolBudget for FixtureAllowance {
    fn checkpoint(&self) -> Result<(), Failure> {
        Ok(())
    }

    fn request(&self) -> Result<(), Failure> {
        Ok(())
    }

    fn attempt(&self) -> Result<(), Failure> {
        Ok(())
    }

    fn reserve(&self, _: ProtocolBytes, _: u64) -> Result<Box<dyn ByteReservation>, Failure> {
        Ok(Box::new(Self))
    }
}

fn endpoint(variable: &str) -> SocketAddr {
    let address: SocketAddr = std::env::var(variable).unwrap().parse().unwrap();
    assert_eq!(address.ip(), Ipv4Addr::LOCALHOST);
    address
}

async fn negotiating_socket(listener: &TcpListener) -> TcpStream {
    let (mut stream, _) = listener.accept().await.unwrap();
    let mut preamble = [0; 7];
    stream.read_exact(&mut preamble).await.unwrap();
    assert_eq!(&preamble, b"hrpc\x09\x00\xdf");
    let length = stream.read_u32().await.unwrap() as usize;
    assert!((1..=128).contains(&length));
    let mut negotiate = vec![0; length];
    stream.read_exact(&mut negotiate).await.unwrap();
    stream
}

fn connection_to(node: SocketAddr) -> Option<String> {
    let output = Command::new("lsof")
        .args([
            "-nP",
            "-a",
            "-p",
            &std::process::id().to_string(),
            "-iTCP",
            "-sTCP:ESTABLISHED",
            "-Fn",
        ])
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let peer = format!("->{node}");
    let mut connections = text
        .lines()
        .filter(|line| line.starts_with('n') && line.ends_with(&peer));
    let connection = connections.next().map(str::to_owned);
    assert!(connections.next().is_none());
    connection
}

#[tokio::test]
#[ignore = "uses a stock Kerberos NameNode and a second test service in its owned KDC"]
async fn stock_namenode_failover_authenticates_the_configured_service_and_honors_the_minimum() {
    let kdc = endpoint("PRISENA_TEST_KDC_ADDRESS");
    let live = endpoint("PRISENA_TEST_NAMENODE_ADDRESS");
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let unavailable = closed.local_addr().unwrap();
    drop(closed);

    let first = name_node(unavailable, "hdfs/unavailable.prisena.test@PRISENA.TEST");
    let second = name_node(live, SERVICE);
    let keytabs = PathBuf::from(std::env::var_os("PRISENA_TEST_KDC_KEYTABS").unwrap());
    let keytab = std::fs::read(keytabs.join("client.keytab")).unwrap();
    let binding = "fixture.ha-namenode";
    let minimum = MinimumProtectionV2::FollowCluster;
    let mut login = operation(Cancellation::default());
    let first_tickets = acquire(
        &config_with_nodes(kdc, &[first], minimum),
        binding,
        BoundKeytab {
            binding_id: binding,
            bytes: &keytab,
        },
        &mut login,
        Duration::from_secs(60),
    )
    .await
    .unwrap();
    let live_tickets = acquire(
        &config(kdc, live, minimum),
        binding,
        BoundKeytab {
            binding_id: binding,
            bytes: &keytab,
        },
        &mut login,
        Duration::from_secs(600),
    )
    .await
    .unwrap();
    assert!(first_tickets.tickets().expires_at() < live_tickets.tickets().expires_at());

    let client = NameNodeClient::for_kerberos_nameservice(
        &config_with_nodes(kdc, &[first, second], minimum),
        vec![first_tickets.share_tickets(), live_tickets.share_tickets()],
    )
    .unwrap();
    let path = HdfsAbsolutePath::new("/browse").unwrap();
    let expected = match std::env::var("PRISENA_TEST_NAMENODE_PROTECTION")
        .unwrap()
        .as_str()
    {
        "integrity" => NameNodeProtection::Integrity,
        "privacy" => NameNodeProtection::Privacy,
        other => panic!("unexpected fixture protection {other}"),
    };
    let facts = KerberosNameNodeFacts {
        service_principal: SERVICE.to_owned(),
        ticket_encryption_type: u16::try_from(live_tickets.tickets().service_enctype()).unwrap(),
        protection: expected,
    };
    let scope = OperationScope::default();
    let mut rpc = Operation::for_storage(
        scope.clone(),
        Instant::now() + Duration::from_secs(15),
        FixtureAllowance,
        3,
    );
    assert_eq!(scope.read_ticket_deadline().unwrap(), None);
    assert_eq!(
        client.get_file_info(&mut rpc, &path).await.unwrap().kind,
        EntryKind::Directory
    );
    assert_eq!(rpc.usage().logical_requests, 1);
    assert_eq!(rpc.usage().physical_attempts, 2);
    let deadline = scope
        .read_ticket_deadline()
        .unwrap()
        .expect("metadata must pin the original generation");
    assert!(deadline <= Instant::now() + Duration::from_secs(60));
    assert_eq!(
        rpc.name_node_observation(),
        Some(&NameNodeObservation::Kerberos(facts.clone()))
    );
    scope.retire(true);
    client.drain();

    let mut rpc = operation(Cancellation::default());
    let wrong_service = NameNodeClient::for_kerberos_nameservice(
        &config_with_nodes(kdc, &[second, first], minimum),
        vec![first_tickets.share_tickets(), live_tickets.share_tickets()],
    )
    .unwrap();
    assert_eq!(
        wrong_service.get_file_info(&mut rpc, &path).await,
        Err(Failure::Protocol)
    );
    assert_eq!(rpc.usage().physical_attempts, 1);
    assert!(rpc.name_node_observation().is_none());

    if expected == NameNodeProtection::Integrity {
        let config = config_with_nodes(kdc, &[second, first], MinimumProtectionV2::PrivacyRequired);
        let client = NameNodeClient::for_kerberos_nameservice(
            &config,
            vec![live_tickets.share_tickets(), first_tickets.share_tickets()],
        )
        .unwrap();
        let mut rpc = operation(Cancellation::default());
        assert_eq!(
            client.get_file_info(&mut rpc, &path).await,
            Err(Failure::KerberosProtectionInsufficient(expected))
        );
        assert_eq!(rpc.usage().physical_attempts, 1);
        assert_eq!(rpc.name_node_minimum_refusal(), Some(&facts));
    }
}

#[tokio::test]
#[ignore = "requires the isolated stock Hadoop Kerberos NameNode fixture"]
async fn stock_name_node_serves_negotiated_sasl_rpcs() {
    let kdc = endpoint("PRISENA_TEST_KDC_ADDRESS");
    let node = endpoint("PRISENA_TEST_NAMENODE_ADDRESS");
    let keytabs = PathBuf::from(std::env::var_os("PRISENA_TEST_KDC_KEYTABS").unwrap());
    let (minimum, expected) = match std::env::var("PRISENA_TEST_NAMENODE_PROTECTION")
        .unwrap()
        .as_str()
    {
        "authentication" => (
            MinimumProtectionV2::FollowCluster,
            NameNodeProtection::Authentication,
        ),
        "integrity" => (
            MinimumProtectionV2::IntegrityRequired,
            NameNodeProtection::Integrity,
        ),
        "privacy" => (
            MinimumProtectionV2::PrivacyRequired,
            NameNodeProtection::Privacy,
        ),
        other => panic!("unsupported fixture protection {other}"),
    };
    let connection = config(kdc, node, minimum);
    let keytab = std::fs::read(keytabs.join("client.keytab")).unwrap();
    let mut login = operation(Cancellation::default());
    let tickets = acquire(
        &connection,
        "fixture.name-node",
        BoundKeytab {
            binding_id: "fixture.name-node",
            bytes: &keytab,
        },
        &mut login,
        Duration::from_secs(600),
    )
    .await
    .unwrap();
    let client =
        NameNodeClient::for_kerberos_session(&connection, tickets.share_tickets()).unwrap();
    let authenticated = KerberosNameNodeFacts {
        service_principal: SERVICE.to_owned(),
        ticket_encryption_type: u16::try_from(tickets.tickets().service_enctype()).unwrap(),
        protection: expected,
    };
    let observed = NameNodeObservation::Kerberos(authenticated.clone());
    let active_cancel = Cancellation::default();
    let mut rpc = operation(active_cancel.clone());
    let root = HdfsAbsolutePath::new("/").unwrap();
    let metadata = client.get_file_info(&mut rpc, &root).await.unwrap();
    assert_eq!(metadata.kind, EntryKind::Directory);
    assert_eq!(rpc.name_node_observation(), Some(&observed));
    let first_socket = connection_to(node).unwrap();
    assert!(
        client
            .get_listing(&mut rpc, &root, None)
            .await
            .unwrap()
            .entries
            .is_empty()
    );
    assert!(
        !client
            .get_server_defaults(&mut rpc)
            .await
            .unwrap()
            .encrypt_data_transfer()
    );
    assert_eq!(rpc.usage().logical_requests, 3);
    assert_eq!(rpc.name_node_observation(), Some(&observed));
    assert_eq!(rpc.usage().physical_attempts, 3);
    assert!(rpc.usage().wire_bytes_received > 0);
    assert_eq!(connection_to(node), Some(first_socket));

    let missing = HdfsAbsolutePath::new("/missing-fixture-source").unwrap();
    let mut failing = operation(Cancellation::default());
    assert_eq!(
        client.get_file_info(&mut failing, &missing).await,
        Err(Failure::NotFound)
    );
    assert!(failing.name_node_observation().is_none());
    assert!(failing.name_node_minimum_refusal().is_none());

    if expected != NameNodeProtection::Privacy {
        let restricted = NameNodeClient::for_kerberos_session(
            &config(kdc, node, MinimumProtectionV2::PrivacyRequired),
            tickets.share_tickets(),
        )
        .unwrap();
        let mut rpc = operation(Cancellation::default());
        assert_eq!(
            restricted.get_file_info(&mut rpc, &root).await,
            Err(Failure::KerberosProtectionInsufficient(expected))
        );
        assert_eq!(rpc.usage().physical_attempts, 1);
        assert!(rpc.name_node_observation().is_none());
        assert_eq!(rpc.name_node_minimum_refusal(), Some(&authenticated));
    }

    // The owned fixture controller can pause the stock NameNode after SUCCESS.
    if let Some(control) = std::env::var_os("PRISENA_TEST_NAMENODE_CONTROL") {
        let control = PathBuf::from(control);
        assert_eq!(
            control.canonicalize().unwrap(),
            keytabs.canonicalize().unwrap()
        );
        std::fs::write(control.join("pause-request"), b"").unwrap();
        tokio::time::timeout(Duration::from_secs(3), async {
            while !control.join("paused").is_file() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        let before = rpc.usage().wire_bytes_sent;
        let (result, ()) = tokio::join!(client.get_file_info(&mut rpc, &root), async {
            tokio::time::sleep(Duration::from_millis(30)).await;
            active_cancel.cancel();
        });
        assert_eq!(result, Err(Failure::Canceled));
        assert!(rpc.usage().wire_bytes_sent > before);
        assert_eq!(connection_to(node), None);
        std::fs::write(control.join("resume-request"), b"").unwrap();
    }

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let interrupted = NameNodeClient::for_kerberos_session(
        &config(kdc, listener.local_addr().unwrap(), minimum),
        tickets.share_tickets(),
    )
    .unwrap();
    let cancellation = Cancellation::default();
    let mut rpc = operation(cancellation.clone());
    let (result, ()) = tokio::join!(interrupted.get_file_info(&mut rpc, &root), async {
        tokio::time::timeout(Duration::from_secs(3), async {
            let mut stream = negotiating_socket(&listener).await;
            cancellation.cancel();
            assert_eq!(stream.read(&mut [0; 1]).await.unwrap(), 0);
        })
        .await
        .unwrap();
    },);
    assert_eq!(result, Err(Failure::Canceled));

    let expiring = acquire(
        &connection,
        "fixture.name-node",
        BoundKeytab {
            binding_id: "fixture.name-node",
            bytes: &keytab,
        },
        &mut operation(Cancellation::default()),
        Duration::from_secs(3),
    )
    .await
    .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stale = NameNodeClient::for_kerberos_session(
        &config(kdc, listener.local_addr().unwrap(), minimum),
        expiring.share_tickets(),
    )
    .unwrap();
    let mut rpc = operation(Cancellation::default());
    let (result, ()) = tokio::join!(stale.get_file_info(&mut rpc, &root), async {
        tokio::time::timeout(Duration::from_secs(5), async {
            let mut stream = negotiating_socket(&listener).await;
            assert_eq!(stream.read(&mut [0; 1]).await.unwrap(), 0);
        })
        .await
        .unwrap();
    });
    assert_eq!(result, Err(Failure::CredentialExpired));
}
