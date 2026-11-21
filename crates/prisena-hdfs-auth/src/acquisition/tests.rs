use std::time::Instant;

use prisena_hdfs_contract::{
    DataNodeAddressModeV2, EndpointInput, HdfsAuthenticationInputV2, MinimumProtectionV2,
    NameNodeInputV2,
};
use prisena_hdfs_nn::{Cancellation, OperationLimits, OperationUsage};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::*;

fn operation(wire_bytes: u64, cancellation: Cancellation) -> Operation {
    Operation::new(
        OperationLimits {
            deadline: Instant::now() + Duration::from_secs(5),
            logical_requests: 8,
            physical_attempts: 32,
            source_bytes: 0,
            wire_bytes,
        },
        cancellation,
    )
}

async fn receive_request(listener: &TcpListener, expected: &[u8]) -> TcpStream {
    time::timeout(Duration::from_secs(2), async {
        let (mut stream, _) = listener.accept().await.unwrap();
        assert_eq!(stream.read_u32().await.unwrap() as usize, expected.len());
        let mut actual = vec![0; expected.len()];
        stream.read_exact(&mut actual).await.unwrap();
        assert_eq!(actual, expected);
        stream
    })
    .await
    .unwrap()
}

fn endpoint(listener: &TcpListener) -> Endpoint {
    Endpoint::new("127.0.0.1", listener.local_addr().unwrap().port()).unwrap()
}

#[tokio::test]
async fn tcp_exchange_retries_a_truncated_body_in_configured_order() {
    let first = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let second = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoints = [endpoint(&first), endpoint(&second)];
    let mut operation = operation(64, Cancellation::default());
    let (reply, ()) = tokio::join!(
        exchange_ordered(&mut operation, &endpoints, b"request", 16),
        async {
            let mut failed = receive_request(&first, b"request").await;
            failed.write_u32(3).await.unwrap();
            failed.write_all(b"a").await.unwrap();
            drop(failed);
            let mut complete = receive_request(&second, b"request").await;
            complete.write_u32(3).await.unwrap();
            complete.write_all(b"abc").await.unwrap();
        }
    );
    assert_eq!(reply.unwrap(), b"abc");
    assert_eq!(
        operation.usage(),
        OperationUsage {
            logical_requests: 1,
            physical_attempts: 2,
            source_bytes: 0,
            wire_bytes_sent: 22,
            wire_bytes_received: 12,
        }
    );
}

#[tokio::test]
async fn invalid_prefix_and_original_wire_limit_stop_before_body_or_fallback() {
    for (prefix, wire_limit, expected) in [
        (0, 64, OperationFailure::Protocol),
        (0x8000_0001, 64, OperationFailure::Protocol),
        (17, 64, OperationFailure::Limit(LimitReason::ProtocolInput)),
        (11, 24, OperationFailure::Limit(LimitReason::WireBytes)),
    ] {
        let first = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let second = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoints = [endpoint(&first), endpoint(&second)];
        let mut operation = operation(wire_limit, Cancellation::default());
        let (reply, ()) = tokio::join!(
            exchange_ordered(&mut operation, &endpoints, b"request", 16),
            async {
                let mut stream = receive_request(&first, b"request").await;
                stream.write_u32(prefix).await.unwrap();
                let mut buffer = [0];
                assert_eq!(
                    time::timeout(Duration::from_secs(1), stream.read(&mut buffer))
                        .await
                        .unwrap()
                        .unwrap(),
                    0
                );
            }
        );
        assert_eq!(reply, Err(expected));
        assert_eq!(operation.usage().physical_attempts, 1);
        assert_eq!(operation.usage().wire_bytes_received, 4);
    }
}

#[tokio::test]
async fn incomplete_wire_allowance_refuses_before_connecting() {
    let endpoints = [Endpoint::new("127.0.0.1", 88).unwrap()];
    let mut operation = operation(10, Cancellation::default());
    assert_eq!(
        exchange_ordered(&mut operation, &endpoints, b"request", 16).await,
        Err(OperationFailure::Limit(LimitReason::WireBytes)),
    );
    assert_eq!(operation.usage().physical_attempts, 0);
    assert_eq!(operation.usage().wire_bytes(), 0);
}

#[tokio::test]
async fn cancellation_closes_the_current_tcp_socket_and_prevents_fallback() {
    let first = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let second = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoints = [endpoint(&first), endpoint(&second)];
    let cancellation = Cancellation::default();
    let mut operation = operation(64, cancellation.clone());
    let (reply, ()) = tokio::join!(
        exchange_ordered(&mut operation, &endpoints, b"request", 16),
        async {
            let mut stream = receive_request(&first, b"request").await;
            cancellation.cancel();
            let mut buffer = [0];
            assert_eq!(
                time::timeout(Duration::from_secs(1), stream.read(&mut buffer))
                    .await
                    .unwrap()
                    .unwrap(),
                0
            );
        }
    );
    assert_eq!(reply, Err(OperationFailure::Canceled));
    assert_eq!(operation.usage().physical_attempts, 1);
}

#[tokio::test]
async fn mismatched_binding_and_keytab_are_refused_before_transport() {
    let config = HdfsConnectionConfigV2::new(
        HdfsAuthenticationInputV2::Kerberos {
            realm: "EXAMPLE.TEST",
            client_principal: "client@EXAMPLE.TEST",
            kdc_endpoints: &[EndpointInput {
                host: "127.0.0.1",
                port: 88,
            }],
        },
        &[NameNodeInputV2 {
            endpoint: EndpointInput {
                host: "namenode.example",
                port: 8020,
            },
            service_principal: Some("nn/namenode.example@EXAMPLE.TEST"),
        }],
        MinimumProtectionV2::FollowCluster,
        DataNodeAddressModeV2::Ip,
        None,
        &[],
    )
    .unwrap();
    let mut operation = operation(64, Cancellation::default());
    for (record_binding, expected) in [
        ("vault.other", AcquisitionFailure::CredentialBinding),
        (
            "vault.original",
            AcquisitionFailure::Keytab(AuthFailure::KeytabFormat),
        ),
    ] {
        let result = acquire(
            &config,
            "vault.original",
            BoundKeytab {
                binding_id: record_binding,
                bytes: &[],
            },
            &mut operation,
            Duration::from_secs(600),
        )
        .await;
        assert_eq!(result.err(), Some(expected));
        assert_eq!(operation.usage(), OperationUsage::default());
    }
}
