use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use prisena_hdfs_contract::{
    DataNodeAddressModeV2, EndpointInput, HdfsAbsolutePath, HdfsAuthenticationInputV2,
    HdfsConnectionConfigV2, MinimumProtectionV2, NameNodeInputV2,
};
use prisena_hdfs_nn::{
    Cancellation, EntryKind, Failure, NameNodeClient, NameNodeProtection, Operation,
    OperationLimits,
};
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;

use crate::{BoundKeytab, acquire};

const REALM: &str = "PRISENA.TEST";
const CLIENT: &str = "client@PRISENA.TEST";
const SERVICE: &str = "hdfs/namenode.prisena.test@PRISENA.TEST";

fn config(
    kdc: SocketAddr,
    node: SocketAddr,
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
        &[NameNodeInputV2 {
            endpoint: EndpointInput {
                host: "127.0.0.1",
                port: node.port(),
            },
            service_principal: Some(SERVICE),
        }],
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

fn endpoint(variable: &str) -> SocketAddr {
    let address: SocketAddr = std::env::var(variable).unwrap().parse().unwrap();
    assert_eq!(address.ip(), Ipv4Addr::LOCALHOST);
    address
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
    let mut rpc = operation(Cancellation::default());
    let root = HdfsAbsolutePath::new("/").unwrap();
    let metadata = client.get_file_info(&mut rpc, &root).await.unwrap();
    assert_eq!(metadata.kind, EntryKind::Directory);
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
    assert_eq!(rpc.usage().physical_attempts, 3);
    assert!(rpc.usage().wire_bytes_received > 0);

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
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut preamble = [0; 7];
            stream.read_exact(&mut preamble).await.unwrap();
            assert_eq!(&preamble, b"hrpc\x09\x00\xdf");
            let length = stream.read_u32().await.unwrap() as usize;
            assert!((1..=128).contains(&length));
            let mut negotiate = vec![0; length];
            stream.read_exact(&mut negotiate).await.unwrap();
            cancellation.cancel();
            assert_eq!(stream.read(&mut negotiate).await.unwrap(), 0);
        })
        .await
        .unwrap();
    },);
    assert_eq!(result, Err(Failure::Canceled));
}
