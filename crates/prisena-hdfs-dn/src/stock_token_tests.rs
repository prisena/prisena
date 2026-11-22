use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use prisena_hdfs_auth::{BoundKeytab, acquire};
use prisena_hdfs_contract::{
    EndpointInput, HdfsAbsolutePath, HdfsAuthenticationInputV2, NameNodeInputV2,
};
use prisena_hdfs_nn::{
    Cancellation, KerberosNameNodeFacts, NameNodeClient, NameNodeObservation, NameNodeProtection,
    OperationLimits,
};
use zeroize::Zeroizing;

use super::*;

const REALM: &str = "PRISENA.TEST";
const CLIENT: &str = "client@PRISENA.TEST";
const SERVICE: &str = "hdfs/namenode.prisena.test@PRISENA.TEST";
const BLOCK_BYTES: usize = 65_536;
const ORACLE: &[u8] = include_bytes!("../../../test-data/prisena-demo.parquet");

struct Fixture {
    name_node: SocketAddr,
    kdc: SocketAddr,
    data_node_port: u16,
    path: HdfsAbsolutePath,
    keytab: Zeroizing<Vec<u8>>,
}

impl Fixture {
    fn read() -> Self {
        let name_node: SocketAddr = std::env::var("PRISENA_TEST_NAMENODE_ADDRESS")
            .unwrap()
            .parse()
            .unwrap();
        let kdc: SocketAddr = std::env::var("PRISENA_TEST_KDC_ADDRESS")
            .unwrap()
            .parse()
            .unwrap();
        assert!(name_node.ip().is_loopback() && kdc.ip().is_loopback());
        let data_node_port = std::env::var("PRISENA_HDFS_FIXTURE_DN_PORT")
            .unwrap()
            .parse()
            .unwrap();
        let path =
            HdfsAbsolutePath::new(&std::env::var("PRISENA_HDFS_FIXTURE_PATH").unwrap()).unwrap();
        let directory = PathBuf::from(std::env::var_os("PRISENA_TEST_KDC_KEYTABS").unwrap());
        let keytab = Zeroizing::new(std::fs::read(directory.join("client.keytab")).unwrap());
        Self {
            name_node,
            kdc,
            data_node_port,
            path,
            keytab,
        }
    }

    async fn connect(&self, minimum: MinimumProtectionV2) -> NameNodeClient {
        let configuration = HdfsConnectionConfigV2::new(
            HdfsAuthenticationInputV2::Kerberos {
                realm: REALM,
                client_principal: CLIENT,
                kdc_endpoints: &[EndpointInput {
                    host: &self.kdc.ip().to_string(),
                    port: self.kdc.port(),
                }],
            },
            &[NameNodeInputV2 {
                endpoint: EndpointInput {
                    host: &self.name_node.ip().to_string(),
                    port: self.name_node.port(),
                },
                service_principal: Some(SERVICE),
            }],
            minimum,
            DataNodeAddressModeV2::Hostname,
            Some(&[EndpointInput {
                host: "127.0.0.1",
                port: self.data_node_port,
            }]),
            &[],
        )
        .unwrap();
        let mut operation = operation(0);
        let tickets = acquire(
            &configuration,
            "stock-token-fixture",
            BoundKeytab {
                binding_id: "stock-token-fixture",
                bytes: &self.keytab,
            },
            &mut operation,
            Duration::from_secs(120),
        )
        .await
        .unwrap();
        NameNodeClient::for_kerberos_session(&configuration, tickets.share_tickets()).unwrap()
    }

    async fn observe(
        &self,
        client: &NameNodeClient,
        operation: &mut Operation,
    ) -> (ServerDefaults, LocatedFile) {
        let defaults = client.get_server_defaults(operation).await.unwrap();
        assert!(!defaults.encrypt_data_transfer());
        let file = client
            .get_located_file_info(operation, &self.path, true)
            .await
            .unwrap();
        assert_eq!(file.entry().length as usize, ORACLE.len());
        assert!(file.blocks().len() > 1);
        assert_eq!(file.blocks()[0].length, BLOCK_BYTES as u64);
        assert!(file.blocks().iter().all(|block| {
            block.replicas().iter().any(|replica| {
                replica.hostname == "127.0.0.1" && replica.port == self.data_node_port
            })
        }));
        (defaults, file)
    }
}

fn operation(source_bytes: u64) -> Operation {
    Operation::new(
        OperationLimits {
            deadline: Instant::now() + Duration::from_secs(10),
            logical_requests: 32,
            physical_attempts: 64,
            source_bytes,
            wire_bytes: 8 * 1024 * 1024,
        },
        Cancellation::default(),
    )
}

#[tokio::test]
#[ignore = "run through the managed stock kerberos-data fixture"]
async fn stock_token_ranges_match_the_local_oracle() {
    let Ok(cohort) = std::env::var("PRISENA_TEST_DATANODE_TOKEN_MODE") else {
        return;
    };
    let wanted = match cohort.as_str() {
        "token-auth" => DataNodeProtection::Authentication,
        "token-integrity" => DataNodeProtection::Integrity,
        "token-privacy" => DataNodeProtection::TripleDesPrivacy,
        _ => panic!("unexpected DataNode cohort"),
    };
    let fixture = Fixture::read();
    let client = fixture.connect(MinimumProtectionV2::FollowCluster).await;
    let start = BLOCK_BYTES - 257;
    let count = 1031;
    // Protected records can arrive ahead of the HDFS packet header. Before
    // issuing a block read, that path admits its largest legal aligned span.
    let source_cap = if wanted == DataNodeProtection::Authentication {
        1536
    } else {
        BLOCK_BYTES as u64 + 512
    };
    let mut read = operation(source_cap);
    let (defaults, file) = fixture.observe(&client, &mut read).await;
    let payload = read_token_range(&mut read, &defaults, &file, start as u64, count)
        .await
        .unwrap();
    assert_eq!(payload, ORACLE[start..start + count]);
    assert_eq!(read.usage().source_bytes, 1536);
    assert_eq!(read.usage().logical_requests, 4);
    assert_eq!(read.data_node_protection(), Some(wanted));

    let mut full = operation(ORACLE.len() as u64);
    let (defaults, complete) = fixture.observe(&client, &mut full).await;
    let payload = read_token_range(&mut full, &defaults, &complete, 0, ORACLE.len())
        .await
        .unwrap();
    assert_eq!(payload, ORACLE);
    assert_eq!(full.usage().source_bytes, ORACLE.len() as u64);
    assert_eq!(full.data_node_protection(), Some(wanted));

    let mut refused = operation(source_cap - 1);
    let (defaults, limited) = fixture.observe(&client, &mut refused).await;
    assert_eq!(
        read_token_range(&mut refused, &defaults, &limited, start as u64, count).await,
        Err(Failure::Limit(LimitReason::SourceBytes))
    );
    assert_eq!(refused.usage().source_bytes, 512);

    let mut bad = operation(0);
    let endpoint = Endpoint::new("127.0.0.1", fixture.data_node_port).unwrap();
    let address = bad.freeze_endpoint(&endpoint).await.unwrap()[0];
    bad.begin_logical_request().unwrap();
    let mut stream = BlockStream {
        stream: bad.connect(address).await.unwrap(),
        operation: &mut bad,
        protection: None,
    };
    let token = file.blocks()[0].token();
    let mut password = Zeroizing::new(token.password.clone());
    password[0] ^= 1;
    let refused = sasl::negotiate(
        &mut stream,
        BlockToken {
            identifier: &token.identifier,
            password: &password,
            kind: &token.kind,
            service: &token.service,
        },
        &mut None,
    )
    .await;
    assert!(matches!(
        refused,
        Err(Failure::Remote | Failure::AccessToken)
    ));
    assert_eq!(bad.usage().source_bytes, 0);

    if wanted != DataNodeProtection::TripleDesPrivacy
        && matches!(
            read.name_node_observation(),
            Some(NameNodeObservation::Kerberos(KerberosNameNodeFacts {
                protection: NameNodeProtection::Privacy,
                ..
            }))
        )
    {
        let strict = fixture.connect(MinimumProtectionV2::PrivacyRequired).await;
        let mut read = operation(count as u64);
        let (defaults, file) = fixture.observe(&strict, &mut read).await;
        assert_eq!(
            read_token_range(&mut read, &defaults, &file, start as u64, count).await,
            Err(Failure::ProtectionInsufficient)
        );
        assert_eq!(read.data_node_protection(), Some(wanted));
        assert_eq!(read.usage().source_bytes, 0);
    }
    println!("Verified stock DataNode {wanted:?}, cross-block data and bounds");
}
