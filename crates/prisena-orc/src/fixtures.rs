//! Deterministic disposable native/IPC acceptance fixture, not Generate.

use orc_rust::proto::{self, stream::Kind};
use prost::Message;

fn rle(values: &[u64]) -> Vec<u8> {
    let mut result = vec![(256 - values.len()) as u8];
    for &value in values {
        let mut value = value;
        while value > 127 {
            result.push(value as u8 | 128);
            value >>= 7;
        }
        result.push(value as u8);
    }
    result
}
fn signed(values: &[i64]) -> Vec<u8> {
    rle(&values
        .iter()
        .map(|value| ((value << 1) ^ (value >> 63)) as u64)
        .collect::<Vec<_>>())
}
fn ty(kind: i32, children: &[u32], names: &[&str]) -> proto::Type {
    proto::Type {
        kind: Some(kind),
        subtypes: children.to_vec(),
        field_names: names.iter().map(|value| value.to_string()).collect(),
        ..Default::default()
    }
}

/// Three fixed rows in two Stripes:
/// id=[1,2,3], label=[alpha,NULL,猫], choice=[Long10,String twenty,Long30],
/// tags=[[a,b],[],[猫]], details.score=[100,NULL,300].
pub fn test_rich_fixture_bytes() -> Result<Vec<u8>, String> {
    let types = vec![
        ty(
            12,
            &[1, 2, 3, 6, 8],
            &["id", "label", "choice", "tags", "details"],
        ),
        ty(4, &[], &[]),
        ty(7, &[], &[]),
        ty(13, &[4, 5], &[]),
        ty(4, &[], &[]),
        ty(7, &[], &[]),
        ty(10, &[7], &[]),
        ty(7, &[], &[]),
        ty(12, &[9], &["score"]),
        ty(4, &[], &[]),
    ];
    let first = vec![
        (1, Kind::Data, signed(&[1, 2])),
        (2, Kind::Present, vec![255, 0b1000_0000]),
        (2, Kind::Length, rle(&[5])),
        (2, Kind::Data, b"alpha".to_vec()),
        (3, Kind::Data, vec![254, 0, 1]),
        (4, Kind::Data, signed(&[10])),
        (5, Kind::Length, rle(&[6])),
        (5, Kind::Data, b"twenty".to_vec()),
        (6, Kind::Length, rle(&[2, 0])),
        (7, Kind::Length, rle(&[1, 1])),
        (7, Kind::Data, b"ab".to_vec()),
        (8, Kind::Present, vec![255, 0b1000_0000]),
        (9, Kind::Data, signed(&[100])),
    ];
    let second = vec![
        (1, Kind::Data, signed(&[3])),
        (2, Kind::Length, rle(&[3])),
        (2, Kind::Data, "猫".as_bytes().to_vec()),
        (3, Kind::Data, vec![255, 0]),
        (4, Kind::Data, signed(&[30])),
        (6, Kind::Length, rle(&[1])),
        (7, Kind::Length, rle(&[3])),
        (7, Kind::Data, "猫".as_bytes().to_vec()),
        (9, Kind::Data, signed(&[300])),
    ];
    let mut bytes = b"ORC".to_vec();
    let mut stripes = Vec::new();
    for (rows, streams) in [(2, first), (1, second)] {
        let offset = bytes.len() as u64;
        let mut directory = Vec::new();
        for (column, kind, data) in streams {
            directory.push(proto::Stream {
                kind: Some(kind as i32),
                column: Some(column),
                length: Some(data.len() as u64),
            });
            bytes.extend(data);
        }
        let data_length = bytes.len() as u64 - offset;
        let footer = proto::StripeFooter {
            streams: directory,
            columns: vec![
                proto::ColumnEncoding {
                    kind: Some(0),
                    ..Default::default()
                };
                types.len()
            ],
            writer_timezone: Some("UTC".into()),
            ..Default::default()
        }
        .encode_to_vec();
        stripes.push(proto::StripeInformation {
            offset: Some(offset),
            index_length: Some(0),
            data_length: Some(data_length),
            footer_length: Some(footer.len() as u64),
            number_of_rows: Some(rows),
            ..Default::default()
        });
        bytes.extend(footer);
    }
    let footer = proto::Footer {
        header_length: Some(3),
        content_length: Some(bytes.len() as u64),
        stripes,
        types,
        number_of_rows: Some(3),
        calendar: Some(2),
        writer: Some(6),
        ..Default::default()
    }
    .encode_to_vec();
    let ps = proto::PostScript {
        footer_length: Some(footer.len() as u64),
        compression: Some(0),
        compression_block_size: Some(256 * 1024),
        version: vec![0, 12],
        metadata_length: Some(0),
        writer_version: Some(6),
        magic: Some("ORC".into()),
        ..Default::default()
    }
    .encode_to_vec();
    bytes.extend(footer);
    bytes.extend_from_slice(&ps);
    bytes.push(u8::try_from(ps.len()).map_err(|_| "Rich fixture PostScript exceeds255 bytes")?);
    if bytes.len() > 16 * 1024 {
        return Err("Rich ORC fixture exceeds16KiB".into());
    }
    Ok(bytes)
}
