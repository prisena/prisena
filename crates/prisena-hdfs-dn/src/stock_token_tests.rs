use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use prisena_hdfs_auth::{BoundKeytab, acquire};
use prisena_hdfs_contract::{
    EndpointInput, HdfsAbsolutePath, HdfsAuthenticationInputV2, NameNodeInputV2,
};
use prisena_hdfs_nn::{Cancellation, NameNodeClient, NameNodeObservation, OperationLimits};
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
    key_mode: bool,
}

impl Fixture {
    fn read(key_mode: bool) -> Self {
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
            key_mode,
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

    async fn observe(&self, client: &NameNodeClient, operation: &mut Operation) -> Source {
        let defaults = client.get_server_defaults(operation).await.unwrap();
        assert_eq!(defaults.encrypt_data_transfer(), self.key_mode);
        let key = if self.key_mode {
            Some(
                client
                    .get_data_encryption_key(operation, &defaults)
                    .await
                    .unwrap(),
            )
        } else {
            None
        };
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
        Source {
            defaults,
            file,
            key,
        }
    }
}

struct Source {
    defaults: ServerDefaults,
    file: LocatedFile,
    key: Option<DataEncryptionKey>,
}

impl Source {
    async fn read(
        &self,
        operation: &mut Operation,
        offset: usize,
        length: usize,
    ) -> Result<Vec<u8>> {
        read_stock_range(
            operation,
            &self.defaults,
            &self.file,
            self.key.as_ref(),
            offset as u64,
            length,
        )
        .await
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
async fn stock_transfer_ranges_match_the_local_oracle() {
    let Ok(cohort) = std::env::var("PRISENA_TEST_DATANODE_MODE") else {
        return;
    };
    let wanted = match cohort.as_str() {
        "token-auth" => DataNodeProtection::Authentication,
        "token-integrity" => DataNodeProtection::Integrity,
        "token-privacy" | "key-3des" => DataNodeProtection::TripleDesPrivacy,
        "token-aes" | "key-aes" => DataNodeProtection::AesCtrPrivacy,
        _ => panic!("unexpected DataNode cohort"),
    };
    let fixture = Fixture::read(cohort.starts_with("key-"));
    let client = fixture.connect(MinimumProtectionV2::FollowCluster).await;
    let start = BLOCK_BYTES - 257;
    let count = 1031;
    // Protected records can arrive ahead of the HDFS packet header. Before
    // issuing a block read, that path admits its largest legal aligned span.
    let source_cap = if matches!(
        wanted,
        DataNodeProtection::Integrity | DataNodeProtection::TripleDesPrivacy
    ) {
        BLOCK_BYTES as u64 + 512
    } else {
        1536
    };
    let mut read = operation(source_cap);
    let source = fixture.observe(&client, &mut read).await;
    let payload = source.read(&mut read, start, count).await.unwrap();
    assert_eq!(payload, ORACLE[start..start + count]);
    assert_eq!(read.usage().source_bytes, 1536);
    assert_eq!(
        read.usage().logical_requests,
        4 + u32::from(fixture.key_mode)
    );
    assert_eq!(read.data_node_protection(), Some(wanted));

    let mut full = operation(ORACLE.len() as u64);
    let complete = fixture.observe(&client, &mut full).await;
    let payload = complete.read(&mut full, 0, ORACLE.len()).await.unwrap();
    assert_eq!(payload, ORACLE);
    assert_eq!(full.usage().source_bytes, ORACLE.len() as u64);
    assert_eq!(full.data_node_protection(), Some(wanted));

    let mut refused = operation(source_cap - 1);
    let limited = fixture.observe(&client, &mut refused).await;
    assert_eq!(
        limited.read(&mut refused, start, count).await,
        Err(Failure::Limit(LimitReason::SourceBytes))
    );
    assert_eq!(refused.usage().source_bytes, 512);

    let mut bad = operation(0);
    let source = fixture.observe(&client, &mut bad).await;
    let block = &source.file.blocks()[0];
    let mut password;
    let credentials = if let Some(key) = &source.key {
        assert!(matches!(
            key.for_block(&source.file, &operation(0), &block.pool),
            Err(Failure::InvalidRequest)
        ));
        assert!(matches!(
            key.for_block(&source.file, &bad, "another-pool"),
            Err(Failure::InvalidRequest)
        ));
        let mut view = key.for_block(&source.file, &bad, &block.pool).unwrap();
        password = Zeroizing::new(view.secret.to_vec());
        password[0] ^= 1;
        view.secret = &password;
        sasl::Credentials::EncryptionKey(view)
    } else {
        let token = block.token();
        password = Zeroizing::new(token.password.clone());
        password[0] ^= 1;
        sasl::Credentials::BlockToken(BlockToken {
            identifier: &token.identifier,
            password: &password,
            kind: &token.kind,
            service: &token.service,
        })
    };
    let endpoint = Endpoint::new("127.0.0.1", fixture.data_node_port).unwrap();
    let address = bad.freeze_endpoint(&endpoint).await.unwrap()[0];
    bad.begin_logical_request().unwrap();
    let mut stream = BlockStream {
        stream: bad.connect(address).await.unwrap(),
        operation: &mut bad,
        protection: None,
    };
    let refused = sasl::negotiate(&mut stream, credentials, &mut sasl::RetryFloor::default()).await;
    assert!(matches!(
        refused,
        Err(Failure::Remote | Failure::AccessToken | Failure::DataEncryptionKeyRefused)
    ));
    assert_eq!(bad.usage().source_bytes, 0);

    let minimum = if wanted == DataNodeProtection::AesCtrPrivacy {
        MinimumProtectionV2::IntegrityRequired
    } else {
        MinimumProtectionV2::PrivacyRequired
    };
    if !wanted.satisfies(minimum)
        && matches!(
            read.name_node_observation(),
            Some(NameNodeObservation::Kerberos(facts)) if facts.protection.satisfies(minimum)
        )
    {
        let strict = fixture.connect(minimum).await;
        let mut read = operation(count as u64);
        let source = fixture.observe(&strict, &mut read).await;
        assert_eq!(
            source.read(&mut read, start, count).await,
            Err(Failure::ProtectionInsufficient)
        );
        assert_eq!(read.data_node_protection_refusal(), Some(wanted));
        assert_eq!(read.data_node_protection(), None);
        assert_eq!(read.usage().source_bytes, 0);
    }
    println!("Verified stock DataNode {wanted:?}, cross-block data and bounds");
}
