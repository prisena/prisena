//! Synthetic token-free/token-bearing protobuf builders for unit callers only.
//! No transport, credential acquisition, file/source grant or native evidence.
use prisena_hdfs_contract::{
    DataNodeMappingInput, EndpointInput, HdfsConnectionConfigV1, ServiceBindingInput,
};

fn varint(mut value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while value >= 128 {
        out.push(value as u8 | 128);
        value >>= 7;
    }
    out.push(value as u8);
    out
}
fn scalar(field: u32, value: u64) -> Vec<u8> {
    [varint(u64::from(field) * 8), varint(value)].concat()
}
fn bytes(field: u32, value: &[u8]) -> Vec<u8> {
    [
        varint(u64::from(field) * 8 + 2),
        varint(value.len() as u64),
        value.to_vec(),
    ]
    .concat()
}
pub fn frame(body: &[u8]) -> Vec<u8> {
    let header = [scalar(1, 7), scalar(2, 0), bytes(7, &[1; 16])].concat();
    [
        varint(header.len() as u64),
        header,
        varint(body.len() as u64),
        body.to_vec(),
    ]
    .concat()
}
#[derive(Clone, Copy)]
pub enum TokenShape {
    Empty,
    Valid,
    Missing,
    MissingService,
}
fn block(ordinal: usize, replicas: usize, token: TokenShape) -> Vec<u8> {
    let extended = [
        bytes(1, b"BP"),
        scalar(2, ordinal as u64 + 1),
        scalar(3, ordinal as u64 + 1),
        scalar(4, 1),
    ]
    .concat();
    let mut out = [bytes(1, &extended), scalar(2, ordinal as u64), scalar(4, 0)].concat();
    for n in 0..replicas {
        let id = [
            bytes(1, b"127.0.0.1"),
            bytes(2, b"fixture.test"),
            bytes(3, format!("dn-{n}").as_bytes()),
            scalar(4, 19866 + n as u64),
            scalar(5, 19000),
            scalar(6, 19001),
        ]
        .concat();
        out.extend(bytes(3, &bytes(1, &id)));
    }
    match token {
        TokenShape::Missing => {}
        TokenShape::Valid => out.extend(bytes(
            5,
            &[
                bytes(1, b"synthetic-id"),
                bytes(2, &[0x5a; 32]),
                bytes(3, b"HDFS_BLOCK_TOKEN"),
                bytes(4, b""),
            ]
            .concat(),
        )),
        TokenShape::Empty | TokenShape::MissingService => {
            let mut fields = [bytes(1, b""), bytes(2, b""), bytes(3, b"")].concat();
            if matches!(token, TokenShape::Empty) {
                fields.extend(bytes(4, b""));
            }
            out.extend(bytes(5, &fields));
        }
    }
    out.extend(bytes(6, &vec![0; replicas]));
    out
}
pub fn response(blocks: usize, replicas: usize, token: TokenShape, changed_tail: bool) -> Vec<u8> {
    let mut locations = [
        scalar(1, blocks as u64),
        scalar(3, 0),
        scalar(5, u64::from(blocks != 0)),
    ]
    .concat();
    for i in 0..blocks {
        locations.extend(bytes(2, &block(i, replicas, token)));
    }
    if blocks != 0 {
        locations.extend(bytes(
            4,
            &block(blocks - 1 + usize::from(changed_tail), replicas, token),
        ));
    }
    let status = [
        scalar(1, 2),
        bytes(2, b""),
        scalar(3, blocks as u64),
        bytes(4, &scalar(1, 0o600)),
        bytes(5, b"alice"),
        bytes(6, b"users"),
        scalar(7, 7),
        scalar(8, 0),
        scalar(10, 1),
        scalar(11, 64),
        bytes(12, &locations),
        scalar(13, 42),
        scalar(18, 0),
    ]
    .concat();
    frame(&bytes(1, &status))
}
pub fn config(replicas: usize) -> HdfsConnectionConfigV1 {
    let mappings = (0..replicas)
        .map(|n| DataNodeMappingInput {
            advertised: EndpointInput {
                host: "127.0.0.1",
                port: 19866 + n as u16,
            },
            connect: EndpointInput {
                host: "127.0.0.1",
                port: 20866 + n as u16,
            },
            principal: "dn/fixture.test@PRISENA.TEST",
        })
        .collect::<Vec<_>>();
    HdfsConnectionConfigV1::new(
        "PRISENA.TEST",
        "alice@PRISENA.TEST",
        &[EndpointInput {
            host: "127.0.0.1",
            port: 18088,
        }],
        ServiceBindingInput {
            endpoint: EndpointInput {
                host: "127.0.0.1",
                port: 18020,
            },
            principal: "nn/fixture.test@PRISENA.TEST",
        },
        &mappings,
    )
    .unwrap()
}
