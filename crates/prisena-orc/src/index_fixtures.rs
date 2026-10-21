//! Disposable deterministic two-row ORC with three real index streams.
use super::*;
use std::io::Write;

pub fn encode_section(bytes: &[u8], compression: CompressionKind) -> Vec<u8> {
    let encoded = match compression {
        CompressionKind::None => return bytes.to_vec(),
        CompressionKind::Zlib => {
            let mut encoder =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
            encoder.write_all(bytes).unwrap();
            encoder.finish().unwrap()
        }
        CompressionKind::Snappy => snap::raw::Encoder::new().compress_vec(bytes).unwrap(),
        CompressionKind::Lz4 => lz4_flex::block::compress(bytes),
        CompressionKind::Zstd => zstd::encode_all(bytes, 1).unwrap(),
        CompressionKind::Lzo => panic!("LZO is outside this test fixture's supported codecs"),
    };
    let mut framed = ((encoded.len() as u32) << 1).to_le_bytes()[..3].to_vec();
    framed.extend(encoded);
    framed
}

pub fn row_index() -> proto::RowIndex {
    proto::RowIndex {
        entry: (1..=2)
            .map(|value| proto::RowIndexEntry {
                positions: vec![0, (value - 1) as u64],
                statistics: Some(proto::ColumnStatistics {
                    number_of_values: Some(1),
                    int_statistics: Some(proto::IntegerStatistics {
                        minimum: Some(value),
                        maximum: Some(value),
                        sum: Some(value),
                    }),
                    has_null: Some(false),
                    ..Default::default()
                }),
            })
            .collect(),
    }
}

pub fn row_index_for(compression: CompressionKind) -> proto::RowIndex {
    let mut index = row_index();
    if compression != CompressionKind::None {
        // Compressed positions have compressed and uncompressed byte offsets
        // before the RLE-consumed-value count; all data is in one chunk.
        for entry in &mut index.entry {
            entry.positions.insert(0, 0);
        }
    }
    index
}

pub fn bloom(utf8: bool) -> proto::BloomFilterIndex {
    proto::BloomFilterIndex {
        bloom_filter: [0x81_u64, 3]
            .into_iter()
            .map(|bits| proto::BloomFilter {
                num_hash_functions: Some(3),
                bitset: if utf8 { vec![] } else { vec![bits] },
                utf8bitset: utf8.then(|| vec![bits as u8]),
            })
            .collect(),
    }
}

/// Returns a complete ORC file, plus requests located from its emitted stream
/// directory. The Bloom bitmaps are declared inspection evidence, not a
/// promise that they implement membership for id=[1,2].
pub fn indexed_orc(compression: CompressionKind) -> (Vec<u8>, Vec<IndexStreamRequest>) {
    let mut bytes = b"ORC".to_vec();
    let mut streams = Vec::new();
    let mut requests = Vec::new();
    for (kind, proto_kind, message) in [
        (
            IndexKind::RowIndex,
            proto::stream::Kind::RowIndex,
            row_index_for(compression).encode_to_vec(),
        ),
        (
            IndexKind::BloomFilter,
            proto::stream::Kind::BloomFilter,
            bloom(false).encode_to_vec(),
        ),
        (
            IndexKind::BloomFilterUtf8,
            proto::stream::Kind::BloomFilterUtf8,
            bloom(true).encode_to_vec(),
        ),
    ] {
        let stored = encode_section(&message, compression);
        requests.push(IndexStreamRequest {
            offset: bytes.len() as u64,
            stored_length: stored.len() as u64,
            kind,
            compression,
            block_size: 256 * 1024,
        });
        streams.push(proto::Stream {
            kind: Some(proto_kind as i32),
            column: Some(1),
            length: Some(stored.len() as u64),
        });
        bytes.extend(stored);
    }
    let index_length = bytes.len() as u64 - 3;
    let data = encode_section(&[254, 2, 4], compression);
    streams.push(proto::Stream {
        kind: Some(proto::stream::Kind::Data as i32),
        column: Some(1),
        length: Some(data.len() as u64),
    });
    bytes.extend_from_slice(&data);
    let stripe_footer = encode_section(
        &proto::StripeFooter {
            streams,
            columns: vec![
                proto::ColumnEncoding {
                    kind: Some(0),
                    ..Default::default()
                };
                2
            ],
            ..Default::default()
        }
        .encode_to_vec(),
        compression,
    );
    bytes.extend_from_slice(&stripe_footer);
    let footer = encode_section(
        &proto::Footer {
            header_length: Some(3),
            content_length: Some(bytes.len() as u64),
            stripes: vec![proto::StripeInformation {
                offset: Some(3),
                index_length: Some(index_length),
                data_length: Some(data.len() as u64),
                footer_length: Some(stripe_footer.len() as u64),
                number_of_rows: Some(2),
                ..Default::default()
            }],
            types: vec![
                proto::Type {
                    kind: Some(12),
                    subtypes: vec![1],
                    field_names: vec!["id".into()],
                    ..Default::default()
                },
                proto::Type {
                    kind: Some(4),
                    ..Default::default()
                },
            ],
            number_of_rows: Some(2),
            row_index_stride: Some(1),
            ..Default::default()
        }
        .encode_to_vec(),
        compression,
    );
    let ps = proto::PostScript {
        footer_length: Some(footer.len() as u64),
        compression: Some(compression as i32),
        compression_block_size: Some(256 * 1024),
        version: vec![0, 12],
        metadata_length: Some(0),
        magic: Some("ORC".into()),
        ..Default::default()
    }
    .encode_to_vec();
    bytes.extend(footer);
    bytes.extend_from_slice(&ps);
    bytes.push(u8::try_from(ps.len()).unwrap());
    (bytes, requests)
}
