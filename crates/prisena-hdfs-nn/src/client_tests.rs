use super::*;
use crate::{Cancellation, EntryKind, OperationLimits};
use prisena_hdfs_contract::{
    DataNodeAddressModeV2, EndpointInput, HdfsAuthenticationInputV2, NameNodeInputV2,
};
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::oneshot,
};

fn simple(address: SocketAddr, minimum: MinimumProtectionV2) -> HdfsConnectionConfigV2 {
    simple_nameservice(&[address], minimum)
}

fn simple_nameservice(
    addresses: &[SocketAddr],
    minimum: MinimumProtectionV2,
) -> HdfsConnectionConfigV2 {
    let hosts: Vec<_> = addresses
        .iter()
        .map(|address| address.ip().to_string())
        .collect();
    let nodes: Vec<_> = addresses
        .iter()
        .zip(&hosts)
        .map(|(address, host)| NameNodeInputV2 {
            endpoint: EndpointInput {
                host,
                port: address.port(),
            },
            service_principal: None,
        })
        .collect();
    HdfsConnectionConfigV2::new(
        HdfsAuthenticationInputV2::Simple {
            user_name: "reader",
        },
        &nodes,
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
            deadline: Instant::now() + Duration::from_secs(5),
            logical_requests: 8,
            physical_attempts: 8,
            source_bytes: 0,
            wire_bytes: 1024 * 1024,
        },
        cancellation,
    )
}

struct Request {
    client: [u8; 16],
    method: String,
    body: Vec<u8>,
    sent: u64,
}

async fn frame(stream: &mut TcpStream) -> Vec<u8> {
    let length = stream.read_u32().await.unwrap() as usize;
    assert!(length <= 8192);
    let mut bytes = vec![0; length];
    stream.read_exact(&mut bytes).await.unwrap();
    bytes
}

async fn request(stream: &mut TcpStream) -> Request {
    let mut preamble = [0; 7];
    stream.read_exact(&mut preamble).await.unwrap();
    assert_eq!(&preamble, b"hrpc\x09\x00\x00");
    let context = frame(stream).await;
    let mut position = 0;
    let connection_header = Message(proto::delimited(&context, &mut position).unwrap());
    assert_eq!(connection_header.need_uint(3).unwrap(), 5); // sint32(-3)
    let client = connection_header.need_bytes(4).unwrap().try_into().unwrap();
    let context_message = Message(proto::delimited(&context, &mut position).unwrap());
    let info = Message(context_message.need_bytes(2).unwrap());
    assert_eq!(info.need_bytes(1).unwrap(), b"reader");
    assert_eq!(info.bytes(2).unwrap(), None);
    assert_eq!(context_message.need_bytes(3).unwrap(), PROTOCOL.as_bytes());
    assert_eq!(position, context.len());

    read_call(stream, client, 1, (11 + context.len()) as u64).await
}

async fn read_call(
    stream: &mut TcpStream,
    client: [u8; 16],
    call_id: u32,
    setup_bytes: u64,
) -> Request {
    let call = frame(stream).await;
    let mut position = 0;
    let rpc = Message(proto::delimited(&call, &mut position).unwrap());
    assert_eq!(rpc.need_uint(1).unwrap(), 2);
    assert_eq!(rpc.need_uint(2).unwrap(), 0);
    assert_eq!(rpc.need_uint(3).unwrap(), u64::from(call_id) * 2);
    assert_eq!(rpc.need_bytes(4).unwrap(), &client);
    let header = Message(proto::delimited(&call, &mut position).unwrap());
    let method = std::str::from_utf8(header.need_bytes(1).unwrap())
        .unwrap()
        .to_owned();
    assert_eq!(header.need_bytes(2).unwrap(), PROTOCOL.as_bytes());
    assert_eq!(header.need_uint(3).unwrap(), 1);
    let body = proto::delimited(&call, &mut position).unwrap().to_vec();
    assert_eq!(position, call.len());
    Request {
        client,
        method,
        body,
        sent: setup_bytes + (4 + call.len()) as u64,
    }
}

fn reply(header: Vec<u8>, body: Option<&[u8]>) -> Vec<u8> {
    let mut payload = Vec::new();
    proto::append_delimited(&mut payload, &header).unwrap();
    if let Some(body) = body {
        proto::append_delimited(&mut payload, body).unwrap();
    }
    let mut bytes = (payload.len() as u32).to_be_bytes().to_vec();
    bytes.extend_from_slice(&payload);
    bytes
}

fn success(client: &[u8; 16], body: &[u8]) -> Vec<u8> {
    success_for(client, 1, body)
}

fn success_for(client: &[u8; 16], call: u64, body: &[u8]) -> Vec<u8> {
    let mut header = Builder::new();
    header.uint(1, call).unwrap();
    header.uint(2, 0).unwrap();
    header.uint(3, 9).unwrap();
    header.bytes(7, client).unwrap();
    header.sint32(8, 0).unwrap();
    reply(header.finish(), Some(body))
}

fn application_error(client: &[u8; 16], call: u64, class: &str) -> Vec<u8> {
    let mut header = Builder::new();
    header.uint(1, call).unwrap();
    header.uint(2, 1).unwrap();
    header.text(4, class).unwrap();
    header.uint(6, 1).unwrap();
    header.bytes(7, client).unwrap();
    reply(header.finish(), None)
}

fn status(name: &str, kind: u64, length: u64, flags: u64, locations: Option<&[u8]>) -> Vec<u8> {
    status_with_file_id(name, kind, length, flags, locations, Some(333))
}

fn status_with_file_id(
    name: &str,
    kind: u64,
    length: u64,
    flags: u64,
    locations: Option<&[u8]>,
    file_id: Option<u64>,
) -> Vec<u8> {
    let mut permission = Builder::new();
    permission.uint(1, 0o644).unwrap();
    let mut status = Builder::new();
    status.uint(1, kind).unwrap();
    status.text(2, name).unwrap();
    status.uint(3, length).unwrap();
    status.bytes(4, &permission.finish()).unwrap();
    status.text(5, "owner").unwrap();
    status.text(6, "group").unwrap();
    status.uint(7, 100).unwrap();
    status.uint(8, 101).unwrap();
    if kind == 3 {
        status.text(9, "/some/target").unwrap();
    }
    if let Some(locations) = locations {
        status.bytes(12, locations).unwrap();
    }
    if let Some(file_id) = file_id {
        status.uint(13, file_id).unwrap();
    }
    status.uint(18, flags).unwrap();
    status.finish()
}

fn response_body(value: &[u8]) -> Vec<u8> {
    let mut body = Builder::new();
    body.bytes(1, value).unwrap();
    body.finish()
}

#[test]
fn a_stock_file_listing_sentinel_retires_the_directory_for_every_file_kind() {
    for flags in [0, 2, 4] {
        let mut listing = Builder::new();
        listing.bytes(1, &status("", 2, 512, flags, None)).unwrap();
        listing.uint(2, 0).unwrap();
        let body = response_body(&listing.finish());
        assert_eq!(
            metadata::directory_listing(&body, "", 5).unwrap_err(),
            Failure::NotDirectory
        );
    }
}

#[tokio::test]
async fn simple_listing_stat_and_defaults_use_stock_context_and_charge_actual_bytes() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = simple(
        listener.local_addr().unwrap(),
        MinimumProtectionV2::FollowCluster,
    );
    let server = tokio::spawn(async move {
        let mut sent = 0;
        let mut received = 0;
        for expected in ["getListing", "getFileInfo", "getServerDefaults"] {
            let (mut stream, _) = listener.accept().await.unwrap();
            let message = request(&mut stream).await;
            received += message.sent;
            assert_eq!(message.method, expected);
            let body = match message.method.as_str() {
                "getListing" => {
                    let parameters = Message(&message.body);
                    assert_eq!(parameters.need_bytes(1).unwrap(), b"/samples");
                    assert_eq!(parameters.need_bytes(2).unwrap(), b"");
                    assert_eq!(parameters.need_uint(3).unwrap(), 0);
                    let mut listing = Builder::new();
                    listing.bytes(1, &status("α", 1, 0, 0, None)).unwrap();
                    listing
                        .bytes(1, &status("rows.parquet", 2, 610, 0, None))
                        .unwrap();
                    listing.uint(2, 1).unwrap();
                    response_body(&listing.finish())
                }
                "getFileInfo" => {
                    assert_eq!(
                        Message(&message.body).need_bytes(1).unwrap(),
                        b"/samples/rows.parquet"
                    );
                    response_body(&status("", 2, 610, 0, None))
                }
                "getServerDefaults" => {
                    assert!(message.body.is_empty());
                    let mut defaults = Builder::new();
                    for (tag, value) in [
                        (1, 128 * 1024 * 1024),
                        (2, 512),
                        (3, 65536),
                        (4, 3),
                        (5, 4096),
                    ] {
                        defaults.uint(tag, value).unwrap();
                    }
                    response_body(&defaults.finish())
                }
                other => panic!("unexpected RPC {other}"),
            };
            let bytes = success(&message.client, &body);
            sent += bytes.len() as u64;
            stream.write_all(&bytes).await.unwrap();
        }
        (sent, received)
    });

    let mut operation = operation(Cancellation::default());
    let client = NameNodeClient::new(&config).unwrap();
    let listing = client
        .get_listing(
            &mut operation,
            &HdfsAbsolutePath::new("/samples").unwrap(),
            None,
        )
        .await
        .unwrap();
    assert_eq!(listing.entries[0].name, "α");
    assert_eq!(listing.entries[0].kind, EntryKind::Directory);
    assert_eq!(listing.next_after(), Some("rows.parquet"));
    let entry = client
        .get_file_info(
            &mut operation,
            &HdfsAbsolutePath::new("/samples/rows.parquet").unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(entry.length, 610);
    assert_eq!(entry.file_id, Some(333));
    assert!(
        !client
            .get_server_defaults(&mut operation)
            .await
            .unwrap()
            .encrypt_data_transfer()
    );
    let (server_sent, server_received) = server.await.unwrap();
    let usage = operation.usage();
    assert_eq!(usage.logical_requests, 3);
    assert_eq!(usage.physical_attempts, 3);
    assert_eq!(usage.source_bytes, 0);
    assert_eq!(usage.wire_bytes_received, server_sent);
    assert_eq!(usage.wire_bytes_sent, server_received);
}

async fn refuse_reply(
    make_reply: impl FnOnce([u8; 16]) -> Vec<u8> + Send + 'static,
) -> (Failure, crate::OperationUsage) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let alternate = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = simple_nameservice(
        &[
            listener.local_addr().unwrap(),
            alternate.local_addr().unwrap(),
        ],
        MinimumProtectionV2::FollowCluster,
    );
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let message = request(&mut stream).await;
        stream.write_all(&make_reply(message.client)).await.unwrap();
    });
    let mut operation = operation(Cancellation::default());
    let error = NameNodeClient::new(&config)
        .unwrap()
        .get_file_info(&mut operation, &HdfsAbsolutePath::new("/data").unwrap())
        .await
        .unwrap_err();
    server.await.unwrap();
    (error, operation.usage())
}

#[tokio::test]
async fn secure_namenode_refuses_simple_with_an_explicit_authentication_failure() {
    let (error, usage) = refuse_reply(|_| {
        let mut header = Builder::new();
        header.uint(1, AUTHORIZATION_FAILED_ID).unwrap();
        header.uint(2, 2).unwrap();
        header.uint(3, 9).unwrap();
        header
            .text(4, "org.apache.hadoop.security.AccessControlException")
            .unwrap();
        header
            .text(
                5,
                "SIMPLE authentication is not enabled.  Available:[TOKEN, KERBEROS]",
            )
            .unwrap();
        header.uint(6, 15).unwrap();
        header.bytes(7, &[]).unwrap();
        header.sint32(8, -1).unwrap();
        reply(header.finish(), None)
    })
    .await;
    assert_eq!(error, Failure::AuthenticationMethod);
    assert!(error.to_string().contains("requires Kerberos"));
    assert_eq!(usage.physical_attempts, 1);
    assert!(usage.wire_bytes_received > 4);
}

#[tokio::test]
async fn uncorrelated_and_oversized_replies_stop_before_metadata_admission() {
    let (error, _) = refuse_reply(|mut client| {
        client[0] ^= 1;
        success(&client, &response_body(&status("", 2, 10, 0, None)))
    })
    .await;
    assert_eq!(error, Failure::Protocol);
    let (error, usage) =
        refuse_reply(|_| (proto::MAX_LOGICAL as u32 + 1).to_be_bytes().to_vec()).await;
    assert_eq!(error, Failure::Limit(LimitReason::ProtocolInput));
    assert_eq!(usage.wire_bytes_received, 4);
}

#[test]
fn sasl_envelopes_cannot_publish_hadoop_application_failures() {
    let client = [2u8; 16];
    for (class, expected) in [
        ("java.io.FileNotFoundException", Failure::NotFound),
        (
            "org.apache.hadoop.security.AccessControlException",
            Failure::PermissionDenied,
        ),
        (
            "org.apache.hadoop.fs.UnresolvedLinkException",
            Failure::UnsupportedSource(UnsupportedSource::Symlink),
        ),
    ] {
        let mut outer = Builder::new();
        outer.uint(1, u64::from(SASL_CALL_ID as u32)).unwrap();
        outer.uint(2, 1).unwrap();
        outer.text(4, class).unwrap();
        assert_eq!(
            response_header(&outer.finish(), &[], SASL_CALL_ID, true),
            Err(Failure::Protocol)
        );

        let mut inner = Builder::new();
        inner.uint(1, u64::from(CALL_ID as u32)).unwrap();
        inner.uint(2, 1).unwrap();
        inner.text(4, class).unwrap();
        inner.bytes(7, &client).unwrap();
        assert_eq!(
            response_header(&inner.finish(), &client, CALL_ID, true),
            Err(expected)
        );
    }
}

#[tokio::test]
async fn cancellation_of_a_waiting_rpc_keeps_the_attempt_and_sent_bytes() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let alternate = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = simple_nameservice(
        &[
            listener.local_addr().unwrap(),
            alternate.local_addr().unwrap(),
        ],
        MinimumProtectionV2::FollowCluster,
    );
    let cancellation = Cancellation::default();
    let server_cancellation = cancellation.clone();
    let (sent, counted) = oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let message = request(&mut stream).await;
        server_cancellation.cancel();
        sent.send(message.sent).unwrap();
    });
    let mut operation = operation(cancellation);
    let failure = NameNodeClient::new(&config)
        .unwrap()
        .get_file_info(&mut operation, &HdfsAbsolutePath::new("/data").unwrap())
        .await
        .unwrap_err();
    assert_eq!(failure, Failure::Canceled);
    assert_eq!(operation.usage().physical_attempts, 1);
    assert_eq!(operation.usage().wire_bytes_sent, counted.await.unwrap());
    assert_eq!(operation.usage().wire_bytes_received, 0);
    server.await.unwrap();
}

#[test]
fn distinguishes_each_unavailable_file_family_and_preserves_empty_closed_files() {
    let configuration = Arc::new(simple(
        "127.0.0.1:8020".parse().unwrap(),
        MinimumProtectionV2::FollowCluster,
    ));
    let operation = operation(Cancellation::default());
    let origin = || ObservationOrigin::new(&configuration, &operation);
    let directory = response_body(&status("", 1, 0, 2, None));
    assert_eq!(
        metadata::file_info(&directory).unwrap().kind,
        EntryKind::Directory
    );
    assert!(matches!(
        metadata::located_file(&directory, origin(), true),
        Err(Failure::NotFile)
    ));
    let mut locations = Builder::new();
    locations.uint(1, 0).unwrap();
    locations.uint(3, 1).unwrap();
    locations.uint(5, 0).unwrap();
    let open_file = locations.finish();
    for (family, wire) in [
        (UnsupportedSource::Symlink, status("", 3, 0, 0, None)),
        (UnsupportedSource::ErasureCoded, status("", 2, 0, 4, None)),
        (UnsupportedSource::EncryptionZone, status("", 2, 0, 2, None)),
        (
            UnsupportedSource::UnderConstruction,
            status("", 2, 57, 0, Some(&open_file)),
        ),
    ] {
        assert_eq!(
            metadata::located_file(&response_body(&wire), origin(), false).err(),
            Some(Failure::UnsupportedSource(family))
        );
    }

    let mut locations = Builder::new();
    locations.uint(1, 0).unwrap();
    locations.uint(3, 0).unwrap();
    locations.uint(5, 0).unwrap();
    let locations = locations.finish();
    let empty = metadata::located_file(
        &response_body(&status("", 2, 0, 0, Some(&locations))),
        origin(),
        false,
    )
    .unwrap();
    assert!(empty.blocks().is_empty());
    assert_eq!(empty.entry().length, 0);

    for file_id in [None, Some(0)] {
        let wire = response_body(&status_with_file_id("", 2, 0, 0, Some(&locations), file_id));
        assert_eq!(
            metadata::located_file(&wire, origin(), false).err(),
            Some(Failure::Protocol)
        );
    }
}

#[test]
fn a_higher_minimum_protection_refuses_a_simple_configuration_before_network_io() {
    let config = simple(
        "127.0.0.1:8020".parse().unwrap(),
        MinimumProtectionV2::IntegrityRequired,
    );
    assert_eq!(
        NameNodeClient::new(&config).err(),
        Some(Failure::ProtectionInsufficient)
    );
}

#[tokio::test]
async fn the_wire_and_logical_allowances_refuse_before_connecting() {
    let config = simple(
        "127.0.0.1:8020".parse().unwrap(),
        MinimumProtectionV2::FollowCluster,
    );
    let client = NameNodeClient::new(&config).unwrap();
    let mut operation = Operation::new(
        OperationLimits {
            deadline: Instant::now() + Duration::from_secs(5),
            logical_requests: 1,
            physical_attempts: 1,
            source_bytes: 0,
            wire_bytes: 1,
        },
        Cancellation::default(),
    );
    let path = HdfsAbsolutePath::new("/samples").unwrap();
    assert_eq!(
        client.get_file_info(&mut operation, &path).await,
        Err(Failure::Limit(LimitReason::WireBytes))
    );
    assert_eq!(
        client.get_file_info(&mut operation, &path).await,
        Err(Failure::Limit(LimitReason::LogicalRequests))
    );
    assert_eq!(operation.usage().logical_requests, 1);
    assert_eq!(operation.usage().physical_attempts, 0);
    assert_eq!(operation.usage().wire_bytes(), 0);
}

#[tokio::test]
async fn a_storage_session_reuses_a_clean_channel_and_rebuilds_after_decode_failure() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = simple(
        listener.local_addr().unwrap(),
        MinimumProtectionV2::FollowCluster,
    );
    let script = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let first = request(&mut stream).await;
        assert_eq!(first.method, "getFileInfo");
        let body = response_body(&status("", 2, 610, 0, None));
        stream
            .write_all(&success(&first.client, &body))
            .await
            .unwrap();

        let second = read_call(&mut stream, first.client, 2, 0).await;
        assert_eq!(second.method, "getFileInfo");
        stream
            .write_all(&success_for(&first.client, 2, &body))
            .await
            .unwrap();

        let third = read_call(&mut stream, first.client, 3, 0).await;
        assert_eq!(third.method, "getFileInfo");
        stream
            .write_all(&success_for(&first.client, 3, &[0]))
            .await
            .unwrap();
        let mut closed = [0];
        assert_eq!(stream.read(&mut closed).await.unwrap(), 0);

        let (mut rebuilt, _) = listener.accept().await.unwrap();
        let fourth = request(&mut rebuilt).await;
        assert_ne!(first.client, fourth.client);
        rebuilt
            .write_all(&success(&fourth.client, &body))
            .await
            .unwrap();
    });

    let client = NameNodeClient::for_storage_session(&config).unwrap();
    let path = HdfsAbsolutePath::new("/samples.parquet").unwrap();
    for expected in [Ok(610), Ok(610), Err(Failure::Protocol), Ok(610)] {
        let mut current = operation(Cancellation::default());
        assert_eq!(
            client
                .get_file_info(&mut current, &path)
                .await
                .map(|info| info.length),
            expected
        );
        assert_eq!(current.usage().physical_attempts, 1);
        current.scope().retire(expected.is_ok());
    }
    script.await.unwrap();
}

#[tokio::test]
async fn each_operation_keeps_its_connection_and_a_draining_loan_cannot_be_replaced() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = simple(
        listener.local_addr().unwrap(),
        MinimumProtectionV2::FollowCluster,
    );
    let script = tokio::spawn(async move {
        let body = response_body(&status("", 2, 512, 0, None));
        let (mut original, _) = listener.accept().await.unwrap();
        let first = request(&mut original).await;
        original
            .write_all(&success(&first.client, &body))
            .await
            .unwrap();

        let (mut idle, _) = listener.accept().await.unwrap();
        let second = request(&mut idle).await;
        assert_ne!(first.client, second.client);
        idle.write_all(&success(&second.client, &body))
            .await
            .unwrap();
        assert_eq!(idle.read(&mut [0]).await.unwrap(), 0);

        read_call(&mut original, first.client, 2, 0).await;
        original
            .write_all(&success_for(&first.client, 2, &body))
            .await
            .unwrap();
    });
    let client = NameNodeClient::for_storage_session(&config).unwrap();
    let path = HdfsAbsolutePath::new("/samples.parquet").unwrap();
    let mut original = operation(Cancellation::default());
    let mut other = operation(Cancellation::default());
    client.get_file_info(&mut original, &path).await.unwrap();
    client.get_file_info(&mut other, &path).await.unwrap();
    other.scope().retire(true);
    client.drain();
    assert_eq!(
        client
            .get_file_info(&mut original, &path)
            .await
            .unwrap()
            .length,
        512
    );
    script.await.unwrap();
    assert_eq!(
        client.get_file_info(&mut original, &path).await,
        Err(Failure::CredentialUnavailable)
    );
    original.scope().retire(false);
}

#[tokio::test]
async fn a_standby_reply_replaces_the_original_socket_and_reuses_the_active_peer() {
    let first = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let second = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = simple_nameservice(
        &[first.local_addr().unwrap(), second.local_addr().unwrap()],
        MinimumProtectionV2::FollowCluster,
    );
    let original_peer = tokio::spawn(async move {
        let (mut stream, _) = first.accept().await.unwrap();
        let request = request(&mut stream).await;
        let body = response_body(&status("", 2, 128, 0, None));
        stream
            .write_all(&success(&request.client, &body))
            .await
            .unwrap();
        read_call(&mut stream, request.client, 2, 0).await;
        stream
            .write_all(&application_error(&request.client, 2, STANDBY_EXCEPTION))
            .await
            .unwrap();
        assert_eq!(stream.read(&mut [0]).await.unwrap(), 0);
    });
    let active_peer = tokio::spawn(async move {
        let (mut stream, _) = second.accept().await.unwrap();
        let request = request(&mut stream).await;
        let body = response_body(&status("", 2, 256, 0, None));
        stream
            .write_all(&success(&request.client, &body))
            .await
            .unwrap();
        for call in 2..=3 {
            read_call(&mut stream, request.client, call, 0).await;
            stream
                .write_all(&success_for(&request.client, u64::from(call), &body))
                .await
                .unwrap();
        }
    });
    let client = NameNodeClient::for_storage_session(&config).unwrap();
    let path = HdfsAbsolutePath::new("/oracle.parquet").unwrap();
    let mut original = operation(Cancellation::default());
    assert_eq!(
        client
            .get_file_info(&mut original, &path)
            .await
            .unwrap()
            .length,
        128
    );
    original.scope().retire(true);

    let mut switched = operation(Cancellation::default());
    assert_eq!(
        client
            .get_file_info(&mut switched, &path)
            .await
            .unwrap()
            .length,
        256
    );
    assert_eq!(switched.usage().logical_requests, 1);
    assert_eq!(switched.usage().physical_attempts, 2);
    assert_eq!(
        client
            .get_file_info(&mut switched, &path)
            .await
            .unwrap()
            .length,
        256
    );
    switched.scope().retire(true);

    let mut next = operation(Cancellation::default());
    assert_eq!(
        client.get_file_info(&mut next, &path).await.unwrap().length,
        256
    );
    assert_eq!(next.usage().physical_attempts, 1);
    original_peer.await.unwrap();
    active_peer.await.unwrap();
}

#[tokio::test]
async fn a_connection_failure_spends_the_same_request_allowance_on_the_other_namenode() {
    let unavailable = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let active = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = simple_nameservice(
        &[
            unavailable.local_addr().unwrap(),
            active.local_addr().unwrap(),
        ],
        MinimumProtectionV2::FollowCluster,
    );
    drop(unavailable);
    let peer = tokio::spawn(async move {
        let (mut stream, _) = active.accept().await.unwrap();
        let request = request(&mut stream).await;
        let body = response_body(&status("", 2, 128, 0, None));
        stream
            .write_all(&success(&request.client, &body))
            .await
            .unwrap();
    });
    let client = NameNodeClient::new(&config).unwrap();
    let path = HdfsAbsolutePath::new("/oracle.parquet").unwrap();
    let mut operation = operation(Cancellation::default());
    assert_eq!(
        client
            .get_file_info(&mut operation, &path)
            .await
            .unwrap()
            .length,
        128
    );
    assert_eq!(operation.usage().logical_requests, 1);
    assert_eq!(operation.usage().physical_attempts, 2);
    peer.await.unwrap();
}

#[tokio::test]
async fn an_untried_peer_reports_the_exhausted_attempt_allowance() {
    let mut listeners = Vec::new();
    for _ in 0..4 {
        listeners.push(TcpListener::bind("127.0.0.1:0").await.unwrap());
    }
    let addresses: Vec<_> = listeners
        .iter()
        .map(|listener| listener.local_addr().unwrap())
        .collect();
    drop(listeners);
    let path = HdfsAbsolutePath::new("/oracle.parquet").unwrap();
    for (count, expected) in [
        (3, Failure::Connect),
        (4, Failure::Limit(LimitReason::PhysicalAttempts)),
    ] {
        let config = simple_nameservice(&addresses[..count], MinimumProtectionV2::FollowCluster);
        let client = NameNodeClient::new(&config).unwrap();
        let mut operation = operation(Cancellation::default());
        assert_eq!(
            client.get_file_info(&mut operation, &path).await,
            Err(expected)
        );
        assert_eq!(operation.usage().physical_attempts, 3);
        assert_eq!(operation.usage().logical_requests, 1);
    }
}

#[tokio::test]
async fn permission_refusal_and_unrecognized_standby_lookalikes_do_not_switch_peers() {
    for (class, expected) in [
        (
            "org.apache.hadoop.security.AccessControlException",
            Failure::PermissionDenied,
        ),
        ("example.StandbyException", Failure::Remote),
    ] {
        let first = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let second = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = simple_nameservice(
            &[first.local_addr().unwrap(), second.local_addr().unwrap()],
            MinimumProtectionV2::FollowCluster,
        );
        let peer = tokio::spawn(async move {
            let (mut stream, _) = first.accept().await.unwrap();
            let request = request(&mut stream).await;
            stream
                .write_all(&application_error(&request.client, 1, class))
                .await
                .unwrap();
        });
        let client = NameNodeClient::for_storage_session(&config).unwrap();
        let path = HdfsAbsolutePath::new("/oracle.parquet").unwrap();
        let mut operation = operation(Cancellation::default());
        assert_eq!(
            client.get_file_info(&mut operation, &path).await,
            Err(expected)
        );
        assert_eq!(operation.usage().physical_attempts, 1);
        peer.await.unwrap();
    }
}

#[cfg(feature = "kerberos")]
#[test]
fn the_operation_retains_the_strongest_verified_namenode_protection() {
    let loan = NameNodeLoan::default();
    let minimum = MinimumProtectionV2::FollowCluster;
    loan.record_protection(NameNodeProtection::Integrity);
    assert_eq!(
        loan.required_protection(minimum),
        MinimumProtectionV2::IntegrityRequired
    );
    loan.record_protection(NameNodeProtection::Privacy);
    loan.record_protection(NameNodeProtection::Authentication);
    assert_eq!(
        loan.required_protection(minimum),
        MinimumProtectionV2::PrivacyRequired
    );
}

#[tokio::test]
#[ignore = "uses the owned stock HA fixture with nn2 Active"]
async fn stock_ha_fixture_uses_the_active_peer_after_an_exact_standby_reply() {
    let endpoints = std::env::var("PRISENA_TEST_HA_NAME_NODES").unwrap();
    let addresses: Vec<SocketAddr> = endpoints
        .split(',')
        .map(|endpoint| endpoint.parse().unwrap())
        .collect();
    assert_eq!(addresses.len(), 2);
    assert!(addresses.iter().all(|address| address.ip().is_loopback()));
    let path = HdfsAbsolutePath::new("/browse/oracle.parquet").unwrap();
    let standby =
        NameNodeClient::new(&simple(addresses[0], MinimumProtectionV2::FollowCluster)).unwrap();
    assert_eq!(
        standby
            .get_file_info(&mut operation(Cancellation::default()), &path)
            .await,
        Err(Failure::Standby)
    );

    let client = NameNodeClient::for_storage_session(&simple_nameservice(
        &addresses,
        MinimumProtectionV2::FollowCluster,
    ))
    .unwrap();
    let mut requests = operation(Cancellation::default());
    let file = client.get_file_info(&mut requests, &path).await.unwrap();
    assert_eq!(file.kind, EntryKind::File);
    assert_eq!(requests.usage().physical_attempts, 2);
    requests.scope().retire(true);
    let mut next = operation(Cancellation::default());
    assert_eq!(client.get_file_info(&mut next, &path).await.unwrap(), file);
    assert_eq!(next.usage().physical_attempts, 1);
}
