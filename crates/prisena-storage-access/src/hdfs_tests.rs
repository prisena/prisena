use super::*;
use crate::{
    BoundFile, LIST_DIRECTORY_ENVELOPE, OPEN_ENVELOPE, OperationEnvelope, RequestScope,
    StorageAccess, StorageSessionHandle, StorageSessionKey,
};
use prisena_hdfs_contract::{
    DataNodeAddressModeV2, DataNodeMappingInputV2, EndpointInput, HdfsAuthenticationInputV2,
    MinimumProtectionV2, NameNodeInputV2,
};
use std::path::PathBuf;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

#[test]
fn a_minimum_refusal_without_rpc_facts_retains_only_the_verified_level() {
    let failure = storage_failure(Failure::KerberosProtectionInsufficient(
        NameNodeProtection::Integrity,
    ));
    assert_eq!(
        failure,
        StorageFailure::ProtectionInsufficient(Some(NegotiatedProtection {
            authentication: AuthenticationMethod::Kerberos,
            responding_name_node: None,
            service_principal: None,
            ticket_encryption_type: None,
            name_node: Protection::Integrity,
            data_node: None,
            data_node_cipher: None,
        }))
    );
}

fn configuration(host: &str, port: u16, user: &str) -> HdfsConnectionConfigV2 {
    HdfsConnectionConfigV2::new(
        HdfsAuthenticationInputV2::Simple { user_name: user },
        &[NameNodeInputV2 {
            endpoint: EndpointInput { host, port },
            service_principal: None,
        }],
        MinimumProtectionV2::FollowCluster,
        DataNodeAddressModeV2::Ip,
        None,
        &[],
    )
    .unwrap()
}

fn session(
    storage: &StorageAccess,
    configuration: &HdfsConnectionConfigV2,
) -> StorageSessionHandle {
    let key = StorageSessionKey {
        connection_id: "fixture-hdfs".to_owned(),
        connection_revision: "revision-1".to_owned(),
        credential_binding: "simple-user".to_owned(),
        trust_epoch: 0,
    };
    let backend = HdfsBackend::new(configuration).unwrap();
    storage.session(key, || backend).unwrap()
}

fn scope(
    storage: &StorageAccess,
    handle: StorageSessionHandle,
    limits: OperationEnvelope,
) -> RequestScope {
    RequestScope {
        session: handle,
        operation: storage.begin_operation(handle, limits, None).unwrap(),
    }
}

fn locator(relative: &str) -> RemoteLocator {
    RemoteLocator::relative(PathBuf::from(relative)).unwrap()
}

fn varint(buffer: &mut Vec<u8>, mut value: u64) {
    while value >= 128 {
        buffer.push((value as u8 & 127) | 128);
        value >>= 7;
    }
    buffer.push(value as u8);
}

fn number(buffer: &mut Vec<u8>, tag: u32, value: u64) {
    varint(buffer, u64::from(tag) << 3);
    varint(buffer, value);
}

fn blob(buffer: &mut Vec<u8>, tag: u32, bytes: &[u8]) {
    varint(buffer, (u64::from(tag) << 3) | 2);
    delimited(buffer, bytes);
}

fn delimited(buffer: &mut Vec<u8>, bytes: &[u8]) {
    varint(buffer, bytes.len() as u64);
    buffer.extend_from_slice(bytes);
}

fn message(build: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut bytes = Vec::new();
    build(&mut bytes);
    bytes
}

fn status(name: &str, kind: u64, len: u64, mtime: u64, locations: Option<&[u8]>) -> Vec<u8> {
    message(|out| {
        number(out, 1, kind);
        blob(out, 2, name.as_bytes());
        number(out, 3, len);
        blob(out, 4, &message(|mode| number(mode, 1, 0o644)));
        blob(out, 5, b"reader");
        blob(out, 6, b"group");
        number(out, 7, mtime);
        number(out, 8, mtime);
        if let Some(locations) = locations {
            number(out, 10, 1);
            number(out, 11, 512);
            blob(out, 12, locations);
        }
        number(out, 13, 42);
    })
}

fn listing(names: &[&str]) -> Vec<u8> {
    message(|out| {
        blob(
            out,
            1,
            &message(|batch| {
                for name in names {
                    blob(batch, 1, &status(name, 2, 1024, 23_456, None));
                }
                number(batch, 2, 0);
            }),
        )
    })
}

fn file(replicas: &[u16], generation: u64) -> Vec<u8> {
    let len = replicas.len() as u64 * 512;
    let locations = message(|out| {
        number(out, 1, len);
        for (index, port) in replicas.iter().copied().enumerate() {
            let node = message(|out| {
                blob(
                    out,
                    1,
                    &message(|id| {
                        blob(id, 1, b"127.0.0.1");
                        blob(id, 2, b"localhost");
                        blob(id, 3, port.to_string().as_bytes());
                        number(id, 4, u64::from(port));
                        number(id, 5, 0);
                        number(id, 6, 0);
                    }),
                )
            });
            let extended = message(|out| {
                blob(out, 1, b"pool-fixture");
                number(out, 2, 710 + index as u64);
                number(out, 3, generation);
                number(out, 4, 512);
            });
            let block = message(|out| {
                blob(out, 1, &extended);
                number(out, 2, index as u64 * 512);
                blob(out, 3, &node);
                number(out, 4, 0);
                blob(out, 5, &[10, 0, 18, 0, 26, 0, 34, 0]);
            });
            blob(out, 2, &block);
        }
        number(out, 3, 0);
        number(out, 5, 1);
    });
    message(|out| blob(out, 1, &status("", 2, len, 23_456, Some(&locations))))
}

fn server_defaults(encrypted: bool) -> Vec<u8> {
    message(|out| {
        blob(
            out,
            1,
            &message(|defaults| {
                for (tag, value) in [(1, 512), (2, 512), (3, 65536), (4, 1), (5, 4096)] {
                    number(defaults, tag, value);
                }
                if encrypted {
                    number(defaults, 6, 1);
                }
            }),
        )
    })
}

#[tokio::test]
async fn simple_encrypted_transfer_is_refused_without_a_key_rpc_or_data_connection() {
    let nn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = configuration("127.0.0.1", nn.local_addr().unwrap().port(), "reader");
    let port = dn.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (mut stream, _) = nn.accept().await.unwrap();
        let client = setup(&mut stream).await;
        exchange(
            &mut stream,
            &client,
            1,
            "getLocatedFileInfo",
            Some("/warehouse/events.parquet"),
            None,
            &file(&[port], 12),
        )
        .await;
        exchange(
            &mut stream,
            &client,
            2,
            "getServerDefaults",
            None,
            None,
            &server_defaults(true),
        )
        .await;
    });
    let storage = StorageAccess::new().unwrap();
    let session = session(&storage, &config);
    let operation = storage
        .begin_operation(
            session,
            OPEN_ENVELOPE,
            Some(std::time::Instant::now() + std::time::Duration::from_secs(3)),
        )
        .unwrap();
    let scope = RequestScope { session, operation };
    let locator = locator("warehouse/events.parquet");
    let observed = storage
        .stat(StatRequest {
            scope,
            locator: locator.clone(),
            kind: StatKind::FileWitness,
        })
        .await
        .unwrap();
    assert_eq!(observed.usage.logical_requests, 2);
    let failed = storage
        .read_range(ReadRangeRequest {
            scope,
            file: BoundFile {
                locator,
                witness: observed.value.witness.unwrap(),
            },
            offset: 0,
            length: 4,
        })
        .await
        .unwrap_err();
    assert_eq!(failed.reason, StorageFailure::UnsupportedDataProtection);
    assert_eq!(failed.usage.physical_attempts, 0);
    assert_eq!(failed.usage.wire_bytes, 0);
    storage.finish_operation(operation);
    server.await.unwrap();
}

fn take_varint(bytes: &mut &[u8]) -> u64 {
    let mut value = 0;
    for shift in (0..70).step_by(7) {
        let byte = bytes[0];
        *bytes = &bytes[1..];
        value |= u64::from(byte & 127) << shift;
        if byte < 128 {
            return value;
        }
    }
    panic!("overlong fixture varint")
}

fn take_blob<'a>(bytes: &mut &'a [u8]) -> &'a [u8] {
    let length = take_varint(bytes) as usize;
    let (chunk, rest) = bytes.split_at(length);
    *bytes = rest;
    chunk
}

fn field_bytes(mut data: &[u8], wanted: u64) -> &[u8] {
    while !data.is_empty() {
        let field = take_varint(&mut data);
        match field & 7 {
            0 => {
                take_varint(&mut data);
            }
            2 => {
                let value = take_blob(&mut data);
                if field >> 3 == wanted {
                    return value;
                }
            }
            wire => panic!("unexpected fixture wire type {wire}"),
        }
    }
    panic!("missing protobuf field {wanted}")
}

async fn rpc_frame(stream: &mut TcpStream) -> Vec<u8> {
    let length = stream.read_u32().await.unwrap() as usize;
    assert!(length <= 16 * 1024);
    let mut contents = vec![0; length];
    stream.read_exact(&mut contents).await.unwrap();
    contents
}

async fn setup(stream: &mut TcpStream) -> [u8; 16] {
    let mut preamble = [0; 7];
    stream.read_exact(&mut preamble).await.unwrap();
    assert_eq!(&preamble, b"hrpc\x09\x00\x00");
    let context = rpc_frame(stream).await;
    let mut fields = context.as_slice();
    let rpc = take_blob(&mut fields);
    let payload = take_blob(&mut fields);
    assert!(fields.is_empty());
    let user = field_bytes(field_bytes(payload, 2), 1);
    assert_eq!(user, b"reader");
    field_bytes(rpc, 4).try_into().unwrap()
}

async fn exchange(
    stream: &mut TcpStream,
    client: &[u8; 16],
    expected_call: u64,
    method: &str,
    path: Option<&str>,
    start_after: Option<&str>,
    response: &[u8],
) {
    let request = rpc_frame(stream).await;
    let mut fields = request.as_slice();
    let mut rpc = take_blob(&mut fields);
    for (field, expected) in [(8, 2), (16, 0), (24, expected_call * 2)] {
        assert_eq!(take_varint(&mut rpc), field);
        assert_eq!(take_varint(&mut rpc), expected);
    }
    assert_eq!(field_bytes(rpc, 4), client);
    assert_eq!(field_bytes(take_blob(&mut fields), 1), method.as_bytes());
    let body = take_blob(&mut fields);
    assert!(fields.is_empty());
    if let Some(path) = path {
        assert_eq!(field_bytes(body, 1), path.as_bytes());
    }
    if let Some(after) = start_after {
        assert_eq!(field_bytes(body, 2), after.as_bytes());
    }
    let header = message(|out| {
        number(out, 1, expected_call);
        number(out, 2, 0);
        blob(out, 7, client);
    });
    let frame = message(|out| {
        delimited(out, &header);
        delimited(out, response);
    });
    stream.write_u32(frame.len() as u32).await.unwrap();
    stream.write_all(&frame).await.unwrap();
}

async fn serve_namenode(listener: TcpListener, a: u16, b: u16) {
    let (mut stream, _) = listener.accept().await.unwrap();
    let first = setup(&mut stream).await;
    let info = message(|out| blob(out, 1, &status("", 2, 1024, 23_456, None)));
    let catalog = vec![
        (
            "getListing",
            Some("/warehouse"),
            Some(""),
            listing(&["a.parquet", "events.parquet"]),
        ),
        (
            "getListing",
            Some("/warehouse"),
            Some("a.parquet"),
            listing(&["events.parquet"]),
        ),
        (
            "getFileInfo",
            Some("/warehouse/events.parquet"),
            None,
            info.clone(),
        ),
        (
            "getLocatedFileInfo",
            Some("/warehouse/events.parquet"),
            None,
            file(&[a, b], 12),
        ),
        ("getServerDefaults", None, None, server_defaults(false)),
        (
            "getLocatedFileInfo",
            Some("/warehouse/events.parquet"),
            None,
            file(&[a, b, a], 12),
        ),
        (
            "getLocatedFileInfo",
            Some("/warehouse/events.parquet"),
            None,
            file(&[a, b], 13),
        ),
        (
            "getLocatedFileInfo",
            Some("/warehouse/events.parquet"),
            None,
            file(&[a, b], 12),
        ),
        ("getServerDefaults", None, None, server_defaults(false)),
    ];
    for (index, (method, path, after, response)) in catalog.into_iter().enumerate() {
        exchange(
            &mut stream,
            &first,
            index as u64 + 1,
            method,
            path,
            after,
            &response,
        )
        .await;
    }
    assert_eq!(stream.read(&mut [0]).await.unwrap(), 0);
    let (mut broken, _) = listener.accept().await.unwrap();
    let broken_client = setup(&mut broken).await;
    assert_ne!(first, broken_client);
    exchange(
        &mut broken,
        &broken_client,
        1,
        "getFileInfo",
        Some("/warehouse/events.parquet"),
        None,
        &[0],
    )
    .await;
    assert_eq!(broken.read(&mut [0]).await.unwrap(), 0);

    let (mut rebuilt, _) = listener.accept().await.unwrap();
    let new_client = setup(&mut rebuilt).await;
    assert_ne!(first, new_client);
    exchange(
        &mut rebuilt,
        &new_client,
        1,
        "getFileInfo",
        Some("/warehouse/events.parquet"),
        None,
        &info,
    )
    .await;
}

#[tokio::test]
async fn the_file_witness_keeps_its_issuer_across_a_defaults_failover() {
    let first = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let second = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let issuer = first.local_addr().unwrap();
    let peers = [issuer, second.local_addr().unwrap()];
    let configuration = HdfsConnectionConfigV2::new(
        HdfsAuthenticationInputV2::Simple {
            user_name: "reader",
        },
        &peers.map(|peer| NameNodeInputV2 {
            endpoint: EndpointInput {
                host: "127.0.0.1",
                port: peer.port(),
            },
            service_principal: None,
        }),
        MinimumProtectionV2::FollowCluster,
        DataNodeAddressModeV2::Ip,
        None,
        &[],
    )
    .unwrap();
    let first = tokio::spawn(async move {
        let (mut stream, _) = first.accept().await.unwrap();
        let client = setup(&mut stream).await;
        exchange(
            &mut stream,
            &client,
            1,
            "getLocatedFileInfo",
            Some("/warehouse/events.parquet"),
            None,
            &file(&[19966, 19967], 12),
        )
        .await;
        let request = rpc_frame(&mut stream).await;
        let mut fields = request.as_slice();
        take_blob(&mut fields);
        assert_eq!(field_bytes(take_blob(&mut fields), 1), b"getServerDefaults");
        let header = message(|out| {
            number(out, 1, 2);
            number(out, 2, 1);
            blob(out, 4, b"org.apache.hadoop.ipc.StandbyException");
            number(out, 6, 1);
            blob(out, 7, &client);
        });
        let frame = message(|out| delimited(out, &header));
        stream.write_u32(frame.len() as u32).await.unwrap();
        stream.write_all(&frame).await.unwrap();
    });
    let second = tokio::spawn(async move {
        let (mut stream, _) = second.accept().await.unwrap();
        let client = setup(&mut stream).await;
        exchange(
            &mut stream,
            &client,
            1,
            "getServerDefaults",
            None,
            None,
            &server_defaults(false),
        )
        .await;
    });
    let storage = StorageAccess::new().unwrap();
    let handle = session(&storage, &configuration);
    let scope = scope(&storage, handle, OPEN_ENVELOPE);
    let reply = storage
        .stat(StatRequest {
            scope,
            locator: locator("warehouse/events.parquet"),
            kind: StatKind::FileWitness,
        })
        .await
        .unwrap();
    assert!(matches!(
        reply.value.witness,
        Some(RevisionWitness::Hdfs(_))
    ));
    assert_eq!(
        reply.negotiated_protection.unwrap().responding_name_node,
        Some(issuer.to_string())
    );
    assert_eq!(reply.usage.logical_requests, 2);
    assert_eq!(reply.usage.physical_attempts, 3);
    storage.finish_operation(scope.operation);
    first.await.unwrap();
    second.await.unwrap();
}

fn packet(offset: u64, ordinal: u64, data: &[u8], checksum: u32, terminal: bool) -> Vec<u8> {
    let header = message(|out| {
        out.push(9);
        out.extend(offset.to_le_bytes());
        out.push(17);
        out.extend(ordinal.to_le_bytes());
        number(out, 3, u64::from(terminal));
        out.push(37);
        out.extend((data.len() as u32).to_le_bytes());
    });
    message(|out| {
        out.extend((4 + if terminal { 0 } else { 4 + data.len() as u32 }).to_be_bytes());
        out.extend((header.len() as u16).to_be_bytes());
        out.extend_from_slice(&header);
        if !terminal {
            out.extend(checksum.to_be_bytes());
        }
        out.extend_from_slice(data);
    })
}

async fn serve_datanode(
    listener: TcpListener,
    block: u64,
    value: u8,
    checksum: u32,
    attempts: &[bool],
) {
    for partial in attempts.iter().copied() {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut preamble = [0; 3];
        stream.read_exact(&mut preamble).await.unwrap();
        assert_eq!(preamble, [0, 28, 81]);
        let mut length = Vec::new();
        loop {
            let byte = stream.read_u8().await.unwrap();
            length.push(byte);
            assert!(length.len() <= 3);
            if byte < 128 {
                break;
            }
        }
        let count = take_varint(&mut length.as_slice()) as usize;
        assert!(count <= 8192);
        let mut request = vec![0; count];
        stream.read_exact(&mut request).await.unwrap();
        let extended = field_bytes(field_bytes(field_bytes(&request, 1), 1), 1);
        let mut encoded = extended;
        assert_eq!(take_varint(&mut encoded), 10);
        assert_eq!(take_blob(&mut encoded), b"pool-fixture");
        assert_eq!(take_varint(&mut encoded), 16);
        assert_eq!(take_varint(&mut encoded), block);
        let response = message(|out| {
            number(out, 1, 0);
            blob(
                out,
                4,
                &message(|checksum| {
                    blob(
                        checksum,
                        1,
                        &message(|kind| {
                            number(kind, 1, 1);
                            number(kind, 2, 512);
                        }),
                    );
                    number(checksum, 2, 0);
                }),
            );
        });
        let framed = message(|out| delimited(out, &response));
        stream.write_all(&framed).await.unwrap();
        let full = packet(0, 0, &[value; 512], checksum, false);
        if partial {
            stream
                .write_all(&full[..full.len() - 512 + 32])
                .await
                .unwrap();
            continue;
        }
        stream.write_all(&full).await.unwrap();
        stream
            .write_all(&packet(512, 1, &[], checksum, true))
            .await
            .unwrap();
        let mut ack = [0; 3];
        stream.read_exact(&mut ack).await.unwrap();
        assert_eq!(ack, [2, 8, 6]);
    }
}

#[tokio::test]
async fn the_backend_reuses_the_session_and_keeps_the_original_file_and_counters() {
    let nn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let b = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let configuration = configuration("127.0.0.1", nn.local_addr().unwrap().port(), "reader");
    let namenode = tokio::spawn(serve_namenode(
        nn,
        a.local_addr().unwrap().port(),
        b.local_addr().unwrap().port(),
    ));
    let first = tokio::spawn(serve_datanode(
        a,
        710,
        b'a',
        0xf9517051,
        &[false, false, true],
    ));
    let second = tokio::spawn(serve_datanode(b, 711, b'b', 0xaa81a4d8, &[false]));
    let storage = StorageAccess::new().unwrap();
    let handle = session(&storage, &configuration);

    let listing_scope = scope(&storage, handle, LIST_DIRECTORY_ENVELOPE);
    let request = ListRequest {
        scope: listing_scope,
        directory: locator("warehouse"),
        max_entries: 1,
        continuation: None,
    };
    let listed = storage.list(request.clone()).await.unwrap();
    assert_eq!(listed.value.entries[0].name, "a.parquet");
    assert_eq!(listed.usage.logical_requests, 1);
    assert_eq!(listed.usage.physical_attempts, 1);
    let expected = NegotiatedProtection {
        responding_name_node: Some(configuration.name_nodes()[0].endpoint().to_string()),
        ..simple_protection()
    };
    assert_eq!(listed.negotiated_protection, Some(expected.clone()));
    let next = storage
        .list(ListRequest {
            continuation: listed.value.continuation,
            ..request.clone()
        })
        .await
        .unwrap();
    assert_eq!(next.value.entries[0].name, "events.parquet");
    assert!(next.value.continuation.is_none());
    storage.finish_operation(listing_scope.operation);

    let path = locator("warehouse/events.parquet");
    let entry_scope = scope(&storage, handle, LIST_DIRECTORY_ENVELOPE);
    let entry = storage
        .stat(StatRequest {
            scope: entry_scope,
            locator: path.clone(),
            kind: StatKind::Entry,
        })
        .await
        .unwrap();
    assert_eq!(entry.value.kind, EntryKind::File);
    assert!(entry.value.witness.is_none());
    storage.finish_operation(entry_scope.operation);

    let read_scope = scope(&storage, handle, OPEN_ENVELOPE);
    let observe = StatRequest {
        scope: read_scope,
        locator: path.clone(),
        kind: StatKind::FileWitness,
    };
    let admitted = storage.stat(observe.clone()).await.unwrap();
    assert_eq!(admitted.usage.logical_requests, 2);
    let witness = admitted.value.witness.unwrap();
    let RevisionWitness::Hdfs(hdfs_witness) = &witness else {
        panic!("expected a HDFS witness");
    };
    assert_eq!(hdfs_witness.file_id(), 42);
    assert_eq!(hdfs_witness.blocks().len(), 2);
    assert_eq!(witness.modified_unix_time(), (23, 456_000_000));
    let bound = BoundFile {
        locator: path.clone(),
        witness: witness.clone(),
    };
    let request_range = ReadRangeRequest {
        scope: read_scope,
        file: bound,
        offset: 500,
        length: 32,
    };
    let range = storage.read_range(request_range.clone()).await.unwrap();
    assert_eq!(
        range.value.as_bytes(),
        [&[b'a'; 12][..], &[b'b'; 20][..]].concat()
    );
    assert_eq!(range.usage.logical_requests, 2);
    assert_eq!(range.usage.physical_attempts, 2);
    assert_eq!(range.usage.source_bytes, 1024);
    assert_eq!(
        range.negotiated_protection,
        Some(NegotiatedProtection {
            data_node: Some(Protection::None),
            ..expected
        })
    );
    let small = ReadRangeRequest {
        offset: 0,
        length: 4,
        ..request_range.clone()
    };
    assert_eq!(
        storage
            .read_range(small.clone())
            .await
            .unwrap()
            .value
            .as_bytes(),
        b"aaaa"
    );
    let appended = storage
        .stat(observe.clone())
        .await
        .unwrap()
        .value
        .witness
        .unwrap();
    assert_eq!(appended.file_len(), 1536);
    assert_ne!(appended, witness);
    let rewritten = storage.stat(observe).await.unwrap().value.witness.unwrap();
    assert_eq!(rewritten.file_len(), witness.file_len());
    assert_ne!(rewritten.canonical_bytes(), witness.canonical_bytes());
    storage.finish_operation(read_scope.operation);
    let fault_scope = scope(&storage, handle, OPEN_ENVELOPE);
    storage
        .stat(StatRequest {
            scope: fault_scope,
            locator: path.clone(),
            kind: StatKind::FileWitness,
        })
        .await
        .unwrap();
    let small = ReadRangeRequest {
        scope: fault_scope,
        ..small
    };
    let incomplete = storage.read_range(small.clone()).await.unwrap_err();
    assert_eq!(incomplete.reason, StorageFailure::EndpointUnavailable);
    assert_eq!(incomplete.usage.source_bytes, 32);
    assert_eq!(incomplete.usage.physical_attempts, 1);

    let drift = storage
        .read_range(ReadRangeRequest {
            file: BoundFile {
                locator: path.clone(),
                witness: rewritten,
            },
            ..small
        })
        .await
        .unwrap_err();
    assert_eq!(drift.reason, StorageFailure::SourceChanged);
    assert_eq!(drift.usage.physical_attempts, 0);
    storage.finish_operation(fault_scope.operation);

    let active = scope(&storage, handle, LIST_DIRECTORY_ENVELOPE);
    let stat = StatRequest {
        scope: active,
        locator: path,
        kind: StatKind::Entry,
    };
    assert_eq!(
        storage.stat(stat.clone()).await.unwrap_err().reason,
        StorageFailure::Protocol
    );
    storage.finish_operation(active.operation);
    let rebuilt = scope(&storage, handle, LIST_DIRECTORY_ENVELOPE);
    assert_eq!(
        storage
            .stat(StatRequest {
                scope: rebuilt,
                ..stat
            })
            .await
            .unwrap()
            .value
            .kind,
        EntryKind::File
    );
    storage.finish_operation(rebuilt.operation);
    namenode.await.unwrap();
    first.await.unwrap();
    second.await.unwrap();
}

#[tokio::test]
#[ignore = "run against the stock SIMPLE Hadoop fixture from #1090"]
async fn stock_fixture_hdfs_backend_reads_parquet_magic() {
    let host =
        std::env::var("PRISENA_HDFS_FIXTURE_HOST").expect("set the stock fixture NameNode host");
    assert_eq!(host, "127.0.0.1");
    let port = std::env::var("PRISENA_HDFS_FIXTURE_PORT")
        .expect("set the stock fixture NameNode port")
        .parse()
        .unwrap();
    let user =
        std::env::var("PRISENA_HDFS_FIXTURE_USER").expect("set the stock fixture SIMPLE user");
    let data_node_port = std::env::var("PRISENA_HDFS_FIXTURE_DN_PORT")
        .expect("set the stock DataNode port")
        .parse()
        .unwrap();
    let path =
        std::env::var("PRISENA_HDFS_FIXTURE_PATH").expect("set an absolute fixture Parquet path");
    let path = HdfsAbsolutePath::new(&path).unwrap();
    let relative = path.as_str().strip_prefix('/').unwrap();
    let file = locator(relative);
    let storage = StorageAccess::new().unwrap();
    let configuration = stock_configuration(&user, port, data_node_port, None);
    let handle = session(&storage, &configuration);
    let scope = scope(&storage, handle, OPEN_ENVELOPE);
    let observed = storage
        .stat(StatRequest {
            scope,
            locator: file.clone(),
            kind: StatKind::FileWitness,
        })
        .await
        .unwrap();
    let bound = BoundFile {
        locator: file,
        witness: observed.value.witness.unwrap(),
    };
    let RevisionWitness::Hdfs(witness) = &bound.witness else {
        panic!("expected the stock HDFS file witness")
    };
    assert_eq!(witness.blocks().len(), 6);
    let tail = bound.witness.file_len().checked_sub(4).unwrap();
    for offset in [0, tail] {
        let read = storage
            .read_range(ReadRangeRequest {
                scope,
                file: bound.clone(),
                offset,
                length: 4,
            })
            .await
            .unwrap();
        assert_eq!(read.value.as_bytes(), b"PAR1");
    }
    let oracle = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-data/prisena-demo.parquet"
    ));
    let start = 65_532;
    let across = storage
        .read_range(ReadRangeRequest {
            scope,
            file: bound.clone(),
            offset: start as u64,
            length: 8,
        })
        .await
        .unwrap();
    assert_eq!(across.value.as_bytes(), &oracle[start..start + 8]);
    drop(across);
    let final_witness = storage
        .stat(StatRequest {
            scope,
            locator: bound.locator.clone(),
            kind: StatKind::FileWitness,
        })
        .await
        .unwrap()
        .value
        .witness
        .unwrap();
    assert_eq!(final_witness, bound.witness);
    storage.finish_operation(scope.operation);
    for cancel in [true, false] {
        stock_read_stops(&user, port, data_node_port, bound.locator.clone(), cancel).await;
    }
}

#[tokio::test]
#[ignore = "uses the owned stock HA fixture and stops its retained first replica"]
async fn stock_ha_reads_from_a_live_replica_after_the_retained_first_peer_stops() {
    let names = std::env::var("PRISENA_TEST_HA_NAME_NODES").unwrap();
    let names: Vec<std::net::SocketAddr> = names
        .split(',')
        .map(|endpoint| endpoint.parse().unwrap())
        .collect();
    assert_eq!(names.len(), 2);
    assert!(names.iter().all(|endpoint| endpoint.ip().is_loopback()));
    let ports = std::env::var("PRISENA_TEST_HA_DATA_PORTS").unwrap();
    let ports: Vec<u16> = ports.split(',').map(|port| port.parse().unwrap()).collect();
    assert_eq!(ports.len(), 3);
    let configuration = HdfsConnectionConfigV2::new(
        HdfsAuthenticationInputV2::Simple {
            user_name: "reader",
        },
        &names
            .iter()
            .map(|endpoint| NameNodeInputV2 {
                endpoint: EndpointInput {
                    host: "127.0.0.1",
                    port: endpoint.port(),
                },
                service_principal: None,
            })
            .collect::<Vec<_>>(),
        MinimumProtectionV2::FollowCluster,
        DataNodeAddressModeV2::Hostname,
        Some(
            &ports
                .iter()
                .map(|port| EndpointInput {
                    host: "localhost",
                    port: *port,
                })
                .collect::<Vec<_>>(),
        ),
        &[],
    )
    .unwrap();
    let storage = StorageAccess::new().unwrap();
    let handle = session(&storage, &configuration);
    let scope = scope(&storage, handle, OPEN_ENVELOPE);
    let location = std::env::var("PRISENA_HDFS_FIXTURE_PATH").unwrap();
    assert_eq!(location, "/browse/oracle.parquet");
    let request = StatRequest {
        scope,
        locator: locator(location.strip_prefix('/').unwrap()),
        kind: StatKind::FileWitness,
    };
    let observation = storage.stat(request.clone()).await.unwrap();
    let initial = observation.negotiated_protection.unwrap();
    assert_eq!(initial.responding_name_node, Some(names[1].to_string()));
    assert_eq!(initial.name_node, Protection::None);
    assert_eq!(initial.data_node, None);
    let file = BoundFile {
        locator: request.locator.clone(),
        witness: observation.value.witness.unwrap(),
    };

    let operation = storage.sessions.operation(scope).unwrap();
    let plan = operation.hdfs.get().unwrap().file.lock().await;
    let replicas = plan.as_ref().unwrap().file.blocks()[0].replicas();
    assert_eq!(replicas.len(), 3);
    assert!(
        replicas
            .iter()
            .all(|replica| replica.hostname == "localhost" && ports.contains(&replica.port))
    );
    let port = replicas[0].port;
    eprintln!(
        "Stock retained replica order: {:?}",
        replicas
            .iter()
            .map(|replica| (replica.hostname.as_str(), replica.port, replica.ip))
            .collect::<Vec<_>>()
    );
    let replica = format!(
        "dn{}",
        ports
            .iter()
            .position(|candidate| *candidate == port)
            .unwrap()
            + 1
    );
    drop(plan);

    let docker =
        std::env::var("PRISENA_HDFS_FIXTURE_DOCKER").unwrap_or_else(|_| "docker".to_owned());
    let container = std::env::var("PRISENA_HDFS_FIXTURE_CONTAINER").unwrap();
    let run = std::env::var("PRISENA_HDFS_FIXTURE_RUN_ID").unwrap();
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../spikes/hdfs-app-acceptance/acceptance.py"
    );
    let status = std::process::Command::new("python3")
        .args([
            "-I",
            "-B",
            script,
            "--docker",
            &docker,
            "stop-datanode",
            &replica,
            "--container-id",
            &container,
            "--run-id",
            &run,
        ])
        .status()
        .unwrap();
    assert!(status.success(), "the retained first DataNode must stop");

    let length = 4096;
    let read = storage
        .read_range(ReadRangeRequest {
            scope,
            file: file.clone(),
            offset: 0,
            length,
        })
        .await
        .unwrap();
    let oracle = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-data/prisena-demo.parquet"
    ));
    assert_eq!(read.value.as_bytes(), &oracle[..length as usize]);
    assert_eq!(read.usage.logical_requests, 1);
    assert!((2..=3).contains(&read.usage.physical_attempts));
    assert_eq!(
        read.negotiated_protection,
        Some(NegotiatedProtection {
            data_node: Some(Protection::None),
            ..initial
        })
    );
    eprintln!(
        "Retained first replica {replica} at localhost:{port} stopped. The exact {length}-byte range took {} attempts under one logical request.",
        read.usage.physical_attempts
    );
    assert_eq!(
        storage.stat(request).await.unwrap().value.witness,
        Some(file.witness)
    );
    storage.finish_operation(scope.operation);
}

fn stock_configuration(
    user: &str,
    namenode_port: u16,
    data_node_port: u16,
    proxy_port: Option<u16>,
) -> HdfsConnectionConfigV2 {
    let effective = EndpointInput {
        host: "127.0.0.1",
        port: proxy_port.unwrap_or(data_node_port),
    };
    let mapping = proxy_port.map(|_| DataNodeMappingInputV2 {
        advertised_endpoint: EndpointInput {
            host: "127.0.0.1",
            port: data_node_port,
        },
        connect_endpoint: effective,
    });
    HdfsConnectionConfigV2::new(
        HdfsAuthenticationInputV2::Simple { user_name: user },
        &[NameNodeInputV2 {
            endpoint: EndpointInput {
                host: "127.0.0.1",
                port: namenode_port,
            },
            service_principal: None,
        }],
        MinimumProtectionV2::FollowCluster,
        DataNodeAddressModeV2::Ip,
        Some(&[effective]),
        mapping.as_slice(),
    )
    .unwrap()
}

async fn stock_read_stops(
    user: &str,
    namenode_port: u16,
    data_node_port: u16,
    locator: RemoteLocator,
    cancel: bool,
) {
    use std::time::{Duration, Instant};
    let (proxy_port, held, proxy) = hold_stock_data_node_reply(data_node_port).await;
    let storage = Arc::new(StorageAccess::new().unwrap());
    let configuration = stock_configuration(user, namenode_port, data_node_port, Some(proxy_port));
    let session = session(&storage, &configuration);
    let operation = storage
        .begin_operation(
            session,
            OPEN_ENVELOPE,
            Some(Instant::now() + Duration::from_secs(5)),
        )
        .unwrap();
    let scope = RequestScope { session, operation };
    let witness = storage
        .stat(StatRequest {
            scope,
            locator: locator.clone(),
            kind: StatKind::FileWitness,
        })
        .await
        .unwrap()
        .value
        .witness
        .unwrap();
    let reading = {
        let storage = Arc::clone(&storage);
        tokio::spawn(async move {
            storage
                .read_range(ReadRangeRequest {
                    scope,
                    file: BoundFile { locator, witness },
                    offset: 0,
                    length: 4,
                })
                .await
        })
    };
    tokio::time::timeout(Duration::from_secs(4), held)
        .await
        .unwrap()
        .unwrap();
    let expected = if cancel {
        storage.cancel_operation(operation);
        StorageFailure::Canceled
    } else {
        StorageFailure::Deadline
    };
    let error = tokio::time::timeout(Duration::from_secs(7), reading)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(error.reason, expected);
    tokio::time::timeout(Duration::from_secs(5), proxy)
        .await
        .unwrap()
        .unwrap();
}

pub(super) async fn hold_stock_data_node_reply(
    data_node_port: u16,
) -> (
    u16,
    tokio::sync::oneshot::Receiver<()>,
    tokio::task::JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_port = listener.local_addr().unwrap().port();
    let (received, held) = tokio::sync::oneshot::channel();
    let proxy = tokio::spawn(async move {
        let (mut application, _) = listener.accept().await.unwrap();
        let mut stock = TcpStream::connect(("127.0.0.1", data_node_port))
            .await
            .unwrap();
        let (mut application_request, _) = application.split();
        let (mut stock_reply, mut stock_request) = stock.split();
        tokio::select! {
            copied = tokio::io::copy(&mut application_request, &mut stock_request) => {
                assert!(copied.is_ok_and(|bytes| bytes > 0));
            }
            () = async {
                stock_reply.read_exact(&mut [0]).await.unwrap();
                received.send(()).unwrap();
                std::future::pending().await
            } => unreachable!(),
        }
    });
    (proxy_port, held, proxy)
}

#[tokio::test]
async fn cancellation_retires_a_loan_and_draining_keeps_the_next_operations_socket() {
    let nn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let configuration = configuration("127.0.0.1", nn.local_addr().unwrap().port(), "reader");
    let script = tokio::spawn(async move {
        let body = message(|out| blob(out, 1, &status("", 2, 512, 23_456, None)));
        let path = Some("/warehouse/events.parquet");
        let (mut old, _) = nn.accept().await.unwrap();
        let old_id = setup(&mut old).await;
        exchange(&mut old, &old_id, 1, "getFileInfo", path, None, &body).await;
        assert_eq!(old.read(&mut [0]).await.unwrap(), 0);

        let (mut held, _) = nn.accept().await.unwrap();
        let held_id = setup(&mut held).await;
        assert_ne!(old_id, held_id);
        exchange(&mut held, &held_id, 1, "getFileInfo", path, None, &body).await;
        // The draining operation retains the exact original connection for
        // the next observation. There is no new SIMPLE preamble.
        exchange(&mut held, &held_id, 2, "getFileInfo", path, None, &body).await;
        assert_eq!(held.read(&mut [0]).await.unwrap(), 0);
    });

    let storage = StorageAccess::new().unwrap();
    let handle = session(&storage, &configuration);
    let initial = scope(&storage, handle, LIST_DIRECTORY_ENVELOPE);
    let stat = StatRequest {
        scope: initial,
        locator: locator("warehouse/events.parquet"),
        kind: StatKind::Entry,
    };
    storage.stat(stat.clone()).await.unwrap();
    storage.cancel_operation(initial.operation);

    let retained = scope(&storage, handle, LIST_DIRECTORY_ENVELOPE);
    let stat = StatRequest {
        scope: retained,
        ..stat
    };
    storage.stat(stat.clone()).await.unwrap();
    storage.drain_session(handle);
    assert_eq!(
        storage
            .begin_operation(handle, LIST_DIRECTORY_ENVELOPE, None)
            .unwrap_err()
            .reason,
        StorageFailure::CredentialUnavailable,
    );
    assert_eq!(
        storage.stat(stat).await.unwrap().value.kind,
        EntryKind::File
    );
    storage.finish_operation(retained.operation);
    script.await.unwrap();
}

async fn seed_listing_totals(
    storage: &StorageAccess,
    scope: RequestScope,
    inspected: usize,
    visible: usize,
) {
    let operation = storage.sessions.operation(scope).unwrap();
    let state = operation.hdfs.get_or_init(OperationState::default);
    *state.directory.lock().await = Some(ListingScope {
        path: HdfsAbsolutePath::new("/warehouse").unwrap(),
        inspected,
        visible,
    });
}

#[tokio::test]
async fn one_directory_honors_original_inspection_and_visible_totals_across_pages() {
    let nn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let configuration = configuration("127.0.0.1", nn.local_addr().unwrap().port(), "reader");
    let script = tokio::spawn(async move {
        let path = Some("/warehouse");
        let (mut inspect, _) = nn.accept().await.unwrap();
        let client = setup(&mut inspect).await;
        exchange(
            &mut inspect,
            &client,
            1,
            "getListing",
            path,
            Some(""),
            &listing(&["a", "b"]),
        )
        .await;
        exchange(
            &mut inspect,
            &client,
            2,
            "getListing",
            path,
            Some("a"),
            &listing(&["b", "c"]),
        )
        .await;
        assert_eq!(inspect.read(&mut [0]).await.unwrap(), 0);

        let (mut visible, _) = nn.accept().await.unwrap();
        let client = setup(&mut visible).await;
        exchange(
            &mut visible,
            &client,
            1,
            "getListing",
            path,
            Some(""),
            &listing(&["a", "b"]),
        )
        .await;
        assert_eq!(visible.read(&mut [0]).await.unwrap(), 0);
    });

    let storage = StorageAccess::new().unwrap();
    let handle = session(&storage, &configuration);
    let inspect = scope(&storage, handle, LIST_DIRECTORY_ENVELOPE);
    seed_listing_totals(&storage, inspect, MAX_DIRECTORY_ENTRIES as usize - 3, 0).await;
    let request = ListRequest {
        scope: inspect,
        directory: locator("warehouse"),
        max_entries: 1,
        continuation: None,
    };
    assert_eq!(
        storage
            .list(ListRequest {
                directory: locator("elsewhere"),
                ..request.clone()
            })
            .await
            .unwrap_err()
            .reason,
        StorageFailure::PermissionDenied
    );
    let listed = storage.list(request.clone()).await.unwrap();
    assert_eq!(listed.value.entries.len(), 1);
    let inspected = storage
        .list(ListRequest {
            continuation: listed.value.continuation,
            ..request.clone()
        })
        .await
        .unwrap_err();
    assert_eq!(
        inspected.reason,
        StorageFailure::Limit(LimitAxis::DirectoryEntries)
    );
    assert_eq!(inspected.usage.logical_requests, 1); // the physical page was checked
    storage.finish_operation(inspect.operation);

    let visible = scope(&storage, handle, LIST_DIRECTORY_ENVELOPE);
    seed_listing_totals(&storage, visible, 0, MAX_VISIBLE_HDFS_ENTRIES - 1).await;
    let request = ListRequest {
        scope: visible,
        max_entries: 2,
        ..request
    };
    let listed = storage.list(request.clone()).await.unwrap();
    assert_eq!(listed.value.entries.len(), 1);
    assert!(listed.value.continuation.is_some());
    let limited = storage
        .list(ListRequest {
            continuation: listed.value.continuation,
            ..request
        })
        .await
        .unwrap_err();
    assert_eq!(
        limited.reason,
        StorageFailure::Limit(LimitAxis::DirectoryEntries)
    );
    assert_eq!(limited.usage.logical_requests, 0); // the total is known before I/O
    storage.finish_operation(visible.operation);
    script.await.unwrap();
}

#[tokio::test]
async fn the_range_scheduler_reserves_hdfs_transfer_headroom_with_each_output() {
    use crate::budget::{MAX_RANGE_BYTES, RangeCapacity, RangeScheduler};
    use std::time::Duration;
    let witness = RevisionWitness::Hdfs(HdfsFileWitness {
        file_id: 1,
        len: 0,
        mtime_ms: 0,
        blocks: Arc::from([]),
    });
    let bytes = witness.range_buffer_bytes(MAX_RANGE_BYTES);
    assert!(bytes > MAX_RANGE_BYTES);
    let scheduler = Arc::new(RangeScheduler::default());
    let job = RangeCapacity::job();
    let mut active = Vec::new();
    for _ in 0..7 {
        active.push(scheduler.take(&job, bytes).await.unwrap());
    }
    assert!(
        tokio::time::timeout(Duration::ZERO, scheduler.take(&job, bytes))
            .await
            .is_err()
    );
    drop(active.pop());
    drop(scheduler.take(&job, bytes).await.unwrap());
}

#[test]
fn protection_configuration_and_server_advertisement_have_distinct_refusals() {
    assert_eq!(
        storage_failure(Failure::ProtectionInsufficient),
        StorageFailure::ProtectionInsufficient(None),
    );
    assert_eq!(
        storage_failure(Failure::UnsupportedDataProtection),
        StorageFailure::UnsupportedDataProtection,
    );
    assert_eq!(storage_failure(Failure::Protocol), StorageFailure::Protocol);
}

#[tokio::test]
async fn only_a_successful_check_replaces_the_active_session() {
    let nn = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = nn.local_addr().unwrap().port();
    let normal = configuration("127.0.0.1", port, "reader");
    let privacy = HdfsConnectionConfigV2::new(
        HdfsAuthenticationInputV2::Simple {
            user_name: "reader",
        },
        &[NameNodeInputV2 {
            endpoint: EndpointInput {
                host: "127.0.0.1",
                port,
            },
            service_principal: None,
        }],
        MinimumProtectionV2::PrivacyRequired,
        DataNodeAddressModeV2::Ip,
        None,
        &[],
    )
    .unwrap();
    let (cancel_ready, cancel_wait) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let path = Some("/warehouse/events.parquet");
        let info = message(|out| blob(out, 1, &status("", 2, 512, 23_456, None)));
        let defaults = server_defaults(false);
        let (mut active, _) = nn.accept().await.unwrap();
        let original = setup(&mut active).await;
        exchange(&mut active, &original, 1, "getFileInfo", path, None, &info).await;

        let (mut invalid, _) = nn.accept().await.unwrap();
        let key = setup(&mut invalid).await;
        assert_ne!(key, original);
        exchange(&mut invalid, &key, 1, "getServerDefaults", None, None, &[0]).await;
        assert_eq!(invalid.read(&mut [0]).await.unwrap(), 0);
        exchange(&mut active, &original, 2, "getFileInfo", path, None, &info).await;

        let (mut abandoned, _) = nn.accept().await.unwrap();
        setup(&mut abandoned).await;
        rpc_frame(&mut abandoned).await;
        cancel_ready.send(()).unwrap();
        assert_eq!(abandoned.read(&mut [0]).await.unwrap(), 0);
        exchange(&mut active, &original, 3, "getFileInfo", path, None, &info).await;

        let (mut rejected, _) = nn.accept().await.unwrap();
        let key = setup(&mut rejected).await;
        exchange(
            &mut rejected,
            &key,
            1,
            "getServerDefaults",
            None,
            None,
            &defaults,
        )
        .await;
        assert_eq!(rejected.read(&mut [0]).await.unwrap(), 0);
        exchange(&mut active, &original, 4, "getFileInfo", path, None, &info).await;

        let (mut promoted, _) = nn.accept().await.unwrap();
        let new = setup(&mut promoted).await;
        exchange(
            &mut promoted,
            &new,
            1,
            "getServerDefaults",
            None,
            None,
            &defaults,
        )
        .await;
        exchange(&mut active, &original, 5, "getFileInfo", path, None, &info).await;
        exchange(&mut active, &original, 6, "getFileInfo", path, None, &info).await;
        assert_eq!(active.read(&mut [0]).await.unwrap(), 0);
        exchange(&mut promoted, &new, 2, "getFileInfo", path, None, &info).await;
    });

    let storage = Arc::new(StorageAccess::new().unwrap());
    let handle = session(&storage, &normal);
    let key = storage.session_key(handle).unwrap();

    let stat = |scope| StatRequest {
        scope,
        locator: locator("warehouse/events.parquet"),
        kind: StatKind::Entry,
    };
    async fn observe_once(
        storage: &StorageAccess,
        handle: StorageSessionHandle,
        request: impl FnOnce(RequestScope) -> StatRequest,
    ) {
        let scope = scope(storage, handle, LIST_DIRECTORY_ENVELOPE);
        storage.stat(request(scope)).await.unwrap();
        storage.finish_operation(scope.operation);
    }
    observe_once(&storage, handle, stat).await;

    let failed = storage
        .check_candidate(key.clone(), HdfsBackend::for_check(&normal).unwrap())
        .await
        .err()
        .expect("malformed reply must refuse the Check");
    assert_eq!(failed.reason, StorageFailure::Protocol);
    assert_eq!(failed.usage.sign_ins, 1);
    observe_once(&storage, handle, stat).await;

    let dropping = {
        let storage = Arc::clone(&storage);
        let key = key.clone();
        let candidate = HdfsBackend::for_check(&normal).unwrap();
        tokio::spawn(async move { storage.check_candidate(key, candidate).await })
    };
    cancel_wait.await.unwrap();
    dropping.abort();
    assert!(dropping.await.err().unwrap().is_cancelled());
    observe_once(&storage, handle, stat).await;

    let refused = storage
        .check_candidate(key.clone(), HdfsBackend::for_check(&privacy).unwrap())
        .await
        .err()
        .expect("privacy requirement cannot pass a SIMPLE Check");
    let expected = NegotiatedProtection {
        responding_name_node: Some(normal.name_nodes()[0].endpoint().to_string()),
        ..simple_protection()
    };
    assert_eq!(
        refused.reason,
        StorageFailure::ProtectionInsufficient(Some(expected.clone()))
    );
    assert_eq!(refused.usage.sign_ins, 1);
    observe_once(&storage, handle, stat).await;

    let checked = storage
        .check_candidate(key.clone(), HdfsBackend::for_check(&normal).unwrap())
        .await
        .unwrap();
    assert_eq!(checked.reply().value, expected);
    assert_eq!(checked.reply().usage.sign_ins, 1);
    assert_eq!(checked.reply().usage.logical_requests, 1);
    let active = scope(&storage, handle, LIST_DIRECTORY_ENVELOPE);
    storage.stat(stat(active)).await.unwrap(); // a verified candidate still has no active slot
    let replacement = checked.promote().unwrap();
    assert_ne!(replacement, handle);
    assert_eq!(
        storage
            .begin_operation(handle, LIST_DIRECTORY_ENVELOPE, None)
            .unwrap_err()
            .reason,
        StorageFailure::CredentialUnavailable
    );
    storage.stat(stat(active)).await.unwrap(); // the admitted old operation still drains
    storage.finish_operation(active.operation);
    observe_once(&storage, replacement, stat).await;

    let limited = storage
        .check_candidate(key.clone(), HdfsBackend::for_check(&normal).unwrap())
        .await
        .err()
        .expect("a fifth Check must hit the Connection cap");
    assert_eq!(
        limited.reason,
        StorageFailure::Limit(LimitAxis::SignInAttempts)
    );
    assert_eq!(limited.usage.physical_attempts, 0);
    assert_eq!(
        storage
            .session(key, || HdfsBackend::new(&normal).unwrap())
            .unwrap(),
        replacement
    );
    server.await.unwrap();
}
