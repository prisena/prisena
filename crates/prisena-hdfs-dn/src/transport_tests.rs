use super::*;
use crate::{checksum::Checksum, proto::Fields};
use prisena_hdfs_contract::{
    DataNodeMappingInputV2, EndpointInput, HdfsAbsolutePath, HdfsAuthenticationInputV2,
    MinimumProtectionV2, NameNodeInputV2,
};
use prisena_hdfs_nn::{Cancellation, NameNodeClient, OperationLimits};
use std::{
    net::{IpAddr, Ipv4Addr},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

const BLOCK_BYTES: usize = 1024;

fn config(address: SocketAddr) -> HdfsConnectionConfigV2 {
    let host = address.ip().to_string();
    HdfsConnectionConfigV2::new(
        HdfsAuthenticationInputV2::Simple {
            user_name: "reader",
        },
        &[NameNodeInputV2 {
            endpoint: EndpointInput {
                host: &host,
                port: address.port(),
            },
            service_principal: None,
        }],
        MinimumProtectionV2::FollowCluster,
        DataNodeAddressModeV2::Ip,
        None,
        &[],
    )
    .unwrap()
}

fn operation(attempts: u32, source: u64) -> Operation {
    Operation::new(
        OperationLimits {
            deadline: Instant::now() + Duration::from_secs(8),
            logical_requests: 16,
            physical_attempts: attempts,
            source_bytes: source,
            wire_bytes: 1024 * 1024,
        },
        Cancellation::default(),
    )
}

fn nested(tag: u32, bytes: &[u8]) -> Vec<u8> {
    let mut builder = Builder::new();
    builder.bytes(tag, bytes).unwrap();
    builder.finish()
}

fn input_fields(fields: &[(u32, u64)]) -> Vec<u8> {
    let mut builder = Builder::new();
    for (tag, value) in fields {
        builder.uint(*tag, *value).unwrap();
    }
    builder.finish()
}

fn located(offset: u64, id: u64, replicas: &[SocketAddr]) -> Vec<u8> {
    let mut block = Builder::new();
    let mut extended = Builder::new();
    extended.bytes(1, b"BP-test").unwrap();
    extended.uint(2, id).unwrap();
    extended.uint(3, 12).unwrap();
    extended.uint(4, BLOCK_BYTES as u64).unwrap();
    block.bytes(1, &extended.finish()).unwrap();
    block.uint(2, offset).unwrap();
    for endpoint in replicas {
        let mut node = Builder::new();
        node.bytes(1, endpoint.ip().to_string().as_bytes()).unwrap();
        node.bytes(2, b"localhost").unwrap();
        node.bytes(3, endpoint.to_string().as_bytes()).unwrap();
        node.uint(4, u64::from(endpoint.port())).unwrap();
        node.uint(5, 0).unwrap();
        node.uint(6, 0).unwrap();
        block.bytes(3, &nested(1, &node.finish())).unwrap();
    }
    block.uint(4, 0).unwrap();
    let mut token = Builder::new();
    for (tag, bytes) in [
        (1, b"id".as_slice()),
        (2, b"pwd".as_slice()),
        (3, b"HDFS_BLOCK_TOKEN".as_slice()),
        (4, b""),
    ] {
        token.bytes(tag, bytes).unwrap();
    }
    block.bytes(5, &token.finish()).unwrap();
    block.finish()
}

fn file_reply(replicas: &[Vec<SocketAddr>]) -> Vec<u8> {
    let length = (replicas.len() * BLOCK_BYTES) as u64;
    let mut locations = Builder::new();
    locations.uint(1, length).unwrap();
    for (index, addresses) in replicas.iter().enumerate() {
        locations
            .bytes(
                2,
                &located((index * BLOCK_BYTES) as u64, 101 + index as u64, addresses),
            )
            .unwrap();
    }
    locations.uint(3, 0).unwrap();
    locations.uint(5, 1).unwrap();
    let mut status = Builder::new();
    status.uint(1, 2).unwrap();
    status.bytes(2, &[]).unwrap();
    status.uint(3, length).unwrap();
    status.bytes(4, &input_fields(&[(1, 0o644)])).unwrap();
    status.bytes(5, b"owner").unwrap();
    status.bytes(6, b"group").unwrap();
    status.uint(7, 1).unwrap();
    status.uint(8, 1).unwrap();
    status.bytes(12, &locations.finish()).unwrap();
    status.uint(13, 42).unwrap();
    nested(1, &status.finish())
}

fn slice_field<'a>(bytes: &'a [u8], position: &mut usize) -> &'a [u8] {
    let length = proto::take_varint(bytes, position).unwrap() as usize;
    let value = &bytes[*position..*position + length];
    *position += length;
    value
}

async fn rpc_frame(stream: &mut TcpStream) -> Vec<u8> {
    let length = stream.read_u32().await.unwrap() as usize;
    assert!(length <= 8192);
    let mut bytes = vec![0; length];
    stream.read_exact(&mut bytes).await.unwrap();
    bytes
}

async fn name_node(
    listener: TcpListener,
    replicas: Vec<Vec<SocketAddr>>,
    encryption: bool,
) -> (u64, u64) {
    let mut sent = 0;
    let mut received = 0;
    for (method, body) in [
        (
            b"getServerDefaults".as_slice(),
            nested(
                1,
                &input_fields(&[
                    (1, 128 * 1024 * 1024),
                    (2, 512),
                    (3, 65536),
                    (4, 1),
                    (5, 4096),
                    (6, u64::from(encryption)),
                ]),
            ),
        ),
        (b"getLocatedFileInfo".as_slice(), file_reply(&replicas)),
    ] {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut preamble = [0; 7];
        stream.read_exact(&mut preamble).await.unwrap();
        assert_eq!(&preamble, b"hrpc\x09\x00\x00");
        let context = rpc_frame(&mut stream).await;
        let call = rpc_frame(&mut stream).await;
        received += (15 + context.len() + call.len()) as u64;
        let mut position = 0;
        let header = Fields::parse(slice_field(&call, &mut position), &[1, 2, 3, 4, 5]).unwrap();
        assert_eq!(header.need_uint(3).unwrap(), 2);
        let client = header.need_bytes(4).unwrap();
        let method_header = Fields::parse(slice_field(&call, &mut position), &[1, 2, 3]).unwrap();
        assert_eq!(method_header.need_bytes(1).unwrap(), method);
        let parameters = slice_field(&call, &mut position);
        if method == b"getLocatedFileInfo" {
            let request = Fields::parse(parameters, &[1, 2]).unwrap();
            assert_eq!(request.need_bytes(1).unwrap(), b"/samples.parquet");
            assert_eq!(request.need_uint(2).unwrap(), 1);
        }
        assert_eq!(position, call.len());
        let mut response = Builder::new();
        response.uint(1, 1).unwrap();
        response.uint(2, 0).unwrap();
        response.bytes(7, client).unwrap();
        let mut frame = proto::delimited(&response.finish()).unwrap();
        frame.extend_from_slice(&proto::delimited(&body).unwrap());
        stream.write_u32(frame.len() as u32).await.unwrap();
        stream.write_all(&frame).await.unwrap();
        sent += (4 + frame.len()) as u64;
    }
    (sent, received)
}

async fn data_request(stream: &mut TcpStream, id: u64, offset: u64, length: u64) -> u64 {
    let mut preamble = [0; 3];
    stream.read_exact(&mut preamble).await.unwrap();
    assert_eq!(preamble, [0, 28, 81]);
    let mut length_prefix = Vec::new();
    loop {
        let byte = stream.read_u8().await.unwrap();
        length_prefix.push(byte);
        assert!(length_prefix.len() <= 3);
        if byte < 128 {
            break;
        }
    }
    let size = proto::take_varint(&length_prefix, &mut 0).unwrap() as usize;
    assert!(size <= 8192);
    let mut bytes = vec![0; size];
    stream.read_exact(&mut bytes).await.unwrap();
    let request = Fields::parse(&bytes, &[1, 2, 3, 4]).unwrap();
    assert_eq!(request.need_uint(2).unwrap(), offset);
    assert_eq!(request.need_uint(3).unwrap(), length);
    assert_eq!(request.need_uint(4).unwrap(), 1);
    let client = Fields::parse(request.need_bytes(1).unwrap(), &[1, 2]).unwrap();
    let base = Fields::parse(client.need_bytes(1).unwrap(), &[1, 2]).unwrap();
    let extended = Fields::parse(base.need_bytes(1).unwrap(), &[1, 2, 3, 4]).unwrap();
    assert_eq!(extended.need_uint(2).unwrap(), id);
    let token = Fields::parse(base.need_bytes(2).unwrap(), &[1, 2, 3, 4]).unwrap();
    assert_eq!(token.need_bytes(2).unwrap(), b"pwd");
    (3 + length_prefix.len() + size) as u64
}

fn packet(offset: u64, sequence: u64, bytes: &[u8], last: bool, corrupt: bool) -> Vec<u8> {
    let mut header = Builder::new();
    header.fixed64(1, offset);
    header.fixed64(2, sequence);
    header.uint(3, u64::from(last)).unwrap();
    header.fixed32(4, bytes.len() as u32);
    let header = header.finish();
    let mut packet = ((4 + bytes.len() + bytes.len().div_ceil(512) * 4) as u32)
        .to_be_bytes()
        .to_vec();
    packet.extend_from_slice(&(header.len() as u16).to_be_bytes());
    packet.extend_from_slice(&header);
    for chunk in bytes.chunks(512) {
        let checksum = Checksum::Crc32c.compute(chunk) ^ u32::from(corrupt);
        packet.extend_from_slice(&checksum.to_be_bytes());
    }
    packet.extend_from_slice(bytes);
    packet
}

#[derive(Clone, Copy)]
enum TransferEnd {
    Ack,
    Eof,
    PartialPacket,
    ReplicaUnavailable,
    Checksum,
    HeaderLimit,
    InvalidSequence,
}

async fn data_node(
    listener: TcpListener,
    id: u64,
    offset: u64,
    length: u64,
    data: Vec<u8>,
    finish: TransferEnd,
) -> (u64, u64) {
    let (mut stream, _) = listener.accept().await.unwrap();
    let mut received = data_request(&mut stream, id, offset, length).await;
    if matches!(finish, TransferEnd::ReplicaUnavailable) {
        let response = proto::delimited(&input_fields(&[(1, 1)])).unwrap();
        stream.write_all(&response).await.unwrap();
        return (response.len() as u64, received);
    }
    let start = offset / 512 * 512;
    let end = (offset + length).div_ceil(512) * 512;
    let mut info = Builder::new();
    info.bytes(1, &input_fields(&[(1, 2), (2, 512)])).unwrap();
    info.uint(2, start).unwrap();
    let mut response = Builder::new();
    response.uint(1, 0).unwrap();
    response.bytes(4, &info.finish()).unwrap();
    let mut bytes = proto::delimited(&response.finish()).unwrap();
    if matches!(finish, TransferEnd::HeaderLimit) {
        bytes.extend_from_slice(&[0, 0, 0, 4]);
        bytes.extend_from_slice(&((MAX_PACKET_HEADER_BYTES + 1) as u16).to_be_bytes());
    } else {
        bytes.extend_from_slice(&packet(
            start,
            u64::from(matches!(finish, TransferEnd::InvalidSequence)),
            &data[start as usize..end as usize],
            false,
            matches!(finish, TransferEnd::Checksum),
        ));
    }
    if matches!(finish, TransferEnd::Ack) {
        bytes.extend_from_slice(&packet(end, 1, &[], true, false));
    }
    if matches!(finish, TransferEnd::PartialPacket) {
        let data_length = (end - start) as usize;
        bytes.truncate(bytes.len() - data_length + 128);
    }
    let sent = bytes.len() as u64;
    stream.write_all(&bytes).await.unwrap();
    if matches!(finish, TransferEnd::Ack) {
        let mut ack = [0; 3];
        stream.read_exact(&mut ack).await.unwrap();
        assert_eq!(ack, [2, 8, 6]);
        received += ack.len() as u64;
    }
    (sent, received)
}

async fn file_on_name_node(
    configuration: &HdfsConnectionConfigV2,
    operation: &mut Operation,
) -> (ServerDefaults, LocatedFile) {
    let client = NameNodeClient::new(configuration).unwrap();
    let defaults = client.get_server_defaults(operation).await.unwrap();
    let file = client
        .get_located_file_info(
            operation,
            &HdfsAbsolutePath::new("/samples.parquet").unwrap(),
            true,
        )
        .await
        .unwrap();
    (defaults, file)
}

fn samples(seed: u8) -> Vec<u8> {
    (0..BLOCK_BYTES)
        .map(|index| (index as u8).wrapping_add(seed))
        .collect()
}

#[tokio::test]
async fn plaintext_range_crosses_blocks_and_charges_a_partly_read_replica() {
    let nn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dn_early = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dn_first = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dn_second = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let configuration = config(nn.local_addr().unwrap());
    let replicas = vec![
        vec![
            dn_early.local_addr().unwrap(),
            dn_first.local_addr().unwrap(),
        ],
        vec![dn_second.local_addr().unwrap()],
    ];
    let expected_head = samples(11);
    let expected_tail = samples(17);
    let nn = tokio::spawn(name_node(nn, replicas, false));
    let early = tokio::spawn(data_node(
        dn_early,
        101,
        700,
        324,
        expected_head.clone(),
        TransferEnd::PartialPacket,
    ));
    let first = tokio::spawn(data_node(
        dn_first,
        101,
        700,
        324,
        expected_head.clone(),
        TransferEnd::Ack,
    ));
    let second = tokio::spawn(data_node(
        dn_second,
        102,
        0,
        376,
        expected_tail.clone(),
        TransferEnd::Ack,
    ));

    let mut operation = operation(5, 1152);
    let (defaults, file) = file_on_name_node(&configuration, &mut operation).await;
    let bytes = read_range(&mut operation, &defaults, &file, 700, 700)
        .await
        .unwrap();
    assert_eq!(
        bytes,
        [&expected_head[700..], &expected_tail[..376]].concat()
    );

    let mut expected_received = 0;
    let mut expected_sent = 0;
    for peer in [nn, early, first, second] {
        let (sent, received) = peer.await.unwrap();
        expected_received += sent;
        expected_sent += received;
    }
    let usage = operation.usage();
    assert_eq!(usage.logical_requests, 4);
    assert_eq!(usage.physical_attempts, 5);
    assert_eq!(usage.source_bytes, 1152);
    assert_eq!(usage.wire_bytes_received, expected_received);
    assert_eq!(usage.wire_bytes_sent, expected_sent);
}

#[tokio::test]
async fn malformed_packet_bad_checksum_and_packet_overflow_are_terminal() {
    for (finish, expected, source) in [
        (TransferEnd::Checksum, Failure::Checksum, 512),
        (
            TransferEnd::HeaderLimit,
            Failure::Limit(LimitReason::ProtocolInput),
            0,
        ),
        (TransferEnd::InvalidSequence, Failure::Protocol, 0),
    ] {
        let nn = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let dn = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let configuration = config(nn.local_addr().unwrap());
        let replicas = vec![vec![dn.local_addr().unwrap()]];
        let nn = tokio::spawn(name_node(nn, replicas, false));
        let dn = tokio::spawn(data_node(dn, 101, 0, 512, samples(2), finish));
        let mut operation = operation(3, 512);
        let (defaults, file) = file_on_name_node(&configuration, &mut operation).await;
        assert_eq!(
            read_range(&mut operation, &defaults, &file, 0, 512).await,
            Err(expected)
        );
        assert_eq!(operation.usage().physical_attempts, 3);
        assert_eq!(operation.usage().source_bytes, source);
        nn.await.unwrap();
        dn.await.unwrap();
    }
}

#[tokio::test]
async fn physical_attempt_limit_stops_a_replica_retry_after_consumed_bytes() {
    let nn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let alternate = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let configuration = config(nn.local_addr().unwrap());
    let replicas = vec![vec![
        dn.local_addr().unwrap(),
        alternate.local_addr().unwrap(),
    ]];
    let nn = tokio::spawn(name_node(nn, replicas, false));
    let dn = tokio::spawn(data_node(dn, 101, 0, 512, samples(2), TransferEnd::Eof));
    let mut operation = operation(3, 1024);
    let (defaults, file) = file_on_name_node(&configuration, &mut operation).await;
    assert_eq!(
        read_range(&mut operation, &defaults, &file, 0, 512).await,
        Err(Failure::Limit(LimitReason::PhysicalAttempts)),
    );
    assert_eq!(operation.usage().physical_attempts, 3);
    assert_eq!(operation.usage().source_bytes, 512);
    nn.await.unwrap();
    dn.await.unwrap();
}

#[tokio::test]
async fn the_source_limit_includes_checksum_alignment_before_reading_a_packet_body() {
    let nn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let configuration = config(nn.local_addr().unwrap());
    let replicas = vec![vec![dn.local_addr().unwrap()]];
    let nn = tokio::spawn(name_node(nn, replicas, false));
    let dn = tokio::spawn(data_node(dn, 101, 1, 100, samples(2), TransferEnd::Eof));
    let mut operation = operation(3, 100);
    let (defaults, file) = file_on_name_node(&configuration, &mut operation).await;
    assert_eq!(
        read_range(&mut operation, &defaults, &file, 1, 100).await,
        Err(Failure::Limit(LimitReason::SourceBytes))
    );
    assert_eq!(operation.usage().source_bytes, 0);
    let (nn_sent, _) = nn.await.unwrap();
    let (dn_sent, _) = dn.await.unwrap();
    assert_eq!(
        nn_sent + dn_sent - operation.usage().wire_bytes_received,
        516
    );
}

#[tokio::test]
async fn encrypted_transfer_advertisement_never_dials_plaintext() {
    let nn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let configuration = config(nn.local_addr().unwrap());
    let replicas = vec![vec![dn.local_addr().unwrap()]];
    let server = tokio::spawn(name_node(nn, replicas, true));
    let mut operation = operation(3, 512);
    let (defaults, file) = file_on_name_node(&configuration, &mut operation).await;
    assert_eq!(
        read_range(&mut operation, &defaults, &file, 0, 512).await,
        Err(Failure::UnsupportedDataProtection)
    );
    assert_eq!(operation.usage().physical_attempts, 2);
    server.await.unwrap();
}

#[tokio::test]
async fn hostname_prefers_an_advertised_ip_only_if_it_is_in_the_frozen_answers() {
    let port = 19_866;
    let configure = |mappings: &[DataNodeMappingInputV2<'_>]| {
        HdfsConnectionConfigV2::new(
            HdfsAuthenticationInputV2::Simple {
                user_name: "reader",
            },
            &[NameNodeInputV2 {
                endpoint: EndpointInput {
                    host: "127.0.0.1",
                    port: 8020,
                },
                service_principal: None,
            }],
            MinimumProtectionV2::FollowCluster,
            DataNodeAddressModeV2::Hostname,
            Some(&[EndpointInput {
                host: "localhost",
                port,
            }]),
            mappings,
        )
        .unwrap()
    };
    let configuration = configure(&[]);
    let mut operation = operation(3, 0);
    let endpoint = Endpoint::new("localhost", port).unwrap();
    let resolved = operation.freeze_endpoint(&endpoint).await.unwrap();
    let last = *resolved.last().unwrap();
    let advertised = DataNodeAddress {
        ip: last.ip(),
        hostname: "localhost".to_owned(),
        port,
    };
    let prioritized = freeze_replicas(
        &mut operation,
        &configuration,
        std::slice::from_ref(&advertised),
    )
    .await
    .unwrap();
    let mut expected = resolved.clone();
    expected.rotate_right(1);
    assert_eq!(prioritized[0].addresses, expected);

    let mapped = configure(&[DataNodeMappingInputV2 {
        advertised_endpoint: EndpointInput {
            host: "localhost",
            port,
        },
        connect_endpoint: EndpointInput {
            host: "LOCALHOST",
            port,
        },
    }]);
    let same_identity = freeze_replicas(&mut operation, &mapped, &[advertised])
        .await
        .unwrap();
    assert_eq!(same_identity[0].addresses, resolved);

    let unlisted = DataNodeAddress {
        ip: IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)),
        hostname: "localhost".to_owned(),
        port,
    };
    let unchanged = freeze_replicas(&mut operation, &configuration, &[unlisted])
        .await
        .unwrap();
    assert_eq!(unchanged[0].addresses, resolved);
    assert_eq!(operation.usage().physical_attempts, 0);
}

#[tokio::test]
async fn hostname_mapping_is_applied_before_the_effective_allowlist_and_resolution() {
    let config = |allowed_host, effective_port| {
        HdfsConnectionConfigV2::new(
            HdfsAuthenticationInputV2::Simple {
                user_name: "reader",
            },
            &[NameNodeInputV2 {
                endpoint: EndpointInput {
                    host: "127.0.0.1",
                    port: 8020,
                },
                service_principal: None,
            }],
            MinimumProtectionV2::FollowCluster,
            DataNodeAddressModeV2::Hostname,
            Some(&[EndpointInput {
                host: allowed_host,
                port: effective_port,
            }]),
            &[DataNodeMappingInputV2 {
                advertised_endpoint: EndpointInput {
                    host: "advertised.example.test",
                    port: 9866,
                },
                connect_endpoint: EndpointInput {
                    host: "localhost",
                    port: effective_port,
                },
            }],
        )
        .unwrap()
    };
    let replica = DataNodeAddress {
        ip: IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)),
        hostname: "ADVERTISED.example.test".to_owned(),
        port: 9866,
    };
    let mut operation = operation(2, 0);
    assert!(
        freeze_replicas(
            &mut operation,
            &config("advertised.example.test", 19866),
            std::slice::from_ref(&replica)
        )
        .await
        .unwrap()
        .is_empty()
    );
    let allowed = freeze_replicas(
        &mut operation,
        &config("LOCALHOST", 19866),
        std::slice::from_ref(&replica),
    )
    .await
    .unwrap();
    assert_eq!(allowed.len(), 1);
    assert!(
        allowed
            .iter()
            .flat_map(|replica| &replica.addresses)
            .all(|address| address.ip().is_loopback() && address.port() == 19866)
    );
    assert_eq!(operation.usage().physical_attempts, 0);
    #[cfg(feature = "kerberos")]
    {
        let mapped_low = freeze_replicas(&mut operation, &config("LOCALHOST", 1023), &[replica])
            .await
            .unwrap();
        assert_eq!(mapped_low.len(), 1);
        assert!(
            mapped_low[0]
                .addresses
                .iter()
                .all(|address| address.port() == 1023)
        );
        let segment = Segment {
            block: Block {
                pool: "BP-test",
                id: 1,
                generation: 1,
                length: 512,
            },
            token: BlockToken {
                identifier: b"id",
                password: b"password",
                kind: "",
                service: "",
            },
            offset: 0,
            length: 512,
        };
        assert!(matches!(
            StockProtection::BlockToken.credentials(
                mapped_low[0].advertised_port,
                segment,
                &operation
            ),
            Ok(Some(sasl::Credentials::BlockToken(_)))
        ));
    }
}

#[cfg(feature = "kerberos")]
#[tokio::test]
async fn privileged_reported_port_uses_the_mapped_endpoint_without_sasl() {
    let nn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let effective_port = dn.local_addr().unwrap().port();
    assert!(effective_port >= 1024);
    let advertised_port = 1023;
    let configuration = HdfsConnectionConfigV2::new(
        HdfsAuthenticationInputV2::Simple {
            user_name: "reader",
        },
        &[NameNodeInputV2 {
            endpoint: EndpointInput {
                host: "127.0.0.1",
                port: nn.local_addr().unwrap().port(),
            },
            service_principal: None,
        }],
        MinimumProtectionV2::FollowCluster,
        DataNodeAddressModeV2::Ip,
        Some(&[EndpointInput {
            host: "127.0.0.1",
            port: effective_port,
        }]),
        &[DataNodeMappingInputV2 {
            advertised_endpoint: EndpointInput {
                host: "127.0.0.1",
                port: advertised_port,
            },
            connect_endpoint: EndpointInput {
                host: "127.0.0.1",
                port: effective_port,
            },
        }],
    )
    .unwrap();
    let nn_task = tokio::spawn(name_node(
        nn,
        vec![vec![SocketAddr::from(([127, 0, 0, 1], advertised_port))]],
        false,
    ));
    let data = samples(18);
    // The scripted peer requires the OP_READ_BLOCK preamble as its first bytes.
    let dn_task = tokio::spawn(data_node(dn, 101, 0, 512, data.clone(), TransferEnd::Ack));
    let mut operation = operation(3, 512);
    let (defaults, file) = file_on_name_node(&configuration, &mut operation).await;
    let configuration = file.bound_configuration(&defaults, &operation).unwrap();
    assert_eq!(
        read_range_on(
            &mut operation,
            &file,
            0,
            512,
            ReadTransport::Stock {
                configuration,
                protection: StockProtection::BlockToken
            },
        )
        .await
        .unwrap(),
        data[..512]
    );
    assert_eq!(
        operation.data_node_protection(),
        Some(DataNodeProtection::Plaintext)
    );
    assert_eq!(operation.usage().physical_attempts, 3);
    nn_task.await.unwrap();
    dn_task.await.unwrap();
}

#[tokio::test]
async fn a_body_prefix_is_counted_before_reusing_the_original_source_allowance() {
    let nn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let alternate = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let configuration = config(nn.local_addr().unwrap());
    let replicas = vec![vec![
        dn.local_addr().unwrap(),
        alternate.local_addr().unwrap(),
    ]];
    let nn = tokio::spawn(name_node(nn, replicas, false));
    let dn = tokio::spawn(data_node(
        dn,
        101,
        0,
        512,
        samples(3),
        TransferEnd::PartialPacket,
    ));
    let mut operation = operation(4, 512);
    let (defaults, file) = file_on_name_node(&configuration, &mut operation).await;
    assert_eq!(
        read_range(&mut operation, &defaults, &file, 0, 512).await,
        Err(Failure::Limit(LimitReason::SourceBytes))
    );
    assert_eq!(operation.usage().source_bytes, 128);
    assert_eq!(operation.usage().physical_attempts, 3);
    nn.await.unwrap();
    dn.await.unwrap();
}

#[tokio::test]
async fn a_stock_block_sender_refusal_advances_to_the_next_replica() {
    let nn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let denied = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let alternate = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let configuration = config(nn.local_addr().unwrap());
    let replicas = vec![vec![
        denied.local_addr().unwrap(),
        alternate.local_addr().unwrap(),
    ]];
    let nn = tokio::spawn(name_node(nn, replicas, false));
    let denied = tokio::spawn(data_node(
        denied,
        101,
        0,
        512,
        samples(9),
        TransferEnd::ReplicaUnavailable,
    ));
    let replica = samples(4);
    let alternate = tokio::spawn(data_node(
        alternate,
        101,
        0,
        512,
        replica.clone(),
        TransferEnd::Ack,
    ));
    let mut operation = operation(4, 512);
    let (defaults, file) = file_on_name_node(&configuration, &mut operation).await;
    assert_eq!(
        read_range(&mut operation, &defaults, &file, 0, 512)
            .await
            .unwrap(),
        replica[..512]
    );
    assert_eq!(operation.usage().logical_requests, 3);
    assert_eq!(operation.usage().physical_attempts, 4);
    let (nn_sent, _) = nn.await.unwrap();
    let (denied_sent, _) = denied.await.unwrap();
    let (alternate_sent, _) = alternate.await.unwrap();
    assert_eq!(
        operation.usage().wire_bytes_received,
        nn_sent + denied_sent + alternate_sent
    );
}

#[tokio::test]
async fn unrelated_namenode_policy_and_another_operation_cannot_authorize_a_range() {
    let plain_nn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let encrypted_nn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let plain = config(plain_nn.local_addr().unwrap());
    let encrypted = config(encrypted_nn.local_addr().unwrap());
    let replicas = vec![vec![dn.local_addr().unwrap()]];
    let plain_request = tokio::spawn(name_node(plain_nn, replicas.clone(), false));
    let encrypted_request = tokio::spawn(name_node(encrypted_nn, replicas, true));
    let mut unrelated = operation(5, 512);
    let mut operation = operation(5, 512);
    let (plain_defaults, plain_file) = file_on_name_node(&plain, &mut operation).await;
    let (_, encrypted_file) = file_on_name_node(&encrypted, &mut operation).await;
    assert_eq!(
        read_range(&mut operation, &plain_defaults, &encrypted_file, 0, 512).await,
        Err(Failure::InvalidRequest)
    );
    assert_eq!(
        read_range(&mut unrelated, &plain_defaults, &plain_file, 0, 512).await,
        Err(Failure::InvalidRequest)
    );
    assert_eq!(operation.usage().physical_attempts, 4);
    assert_eq!(unrelated.usage().physical_attempts, 0);
    plain_request.await.unwrap();
    encrypted_request.await.unwrap();
}
