use super::*;
use std::io::{Cursor, Read, Seek, SeekFrom};

fn open(bytes: &[u8], kind: IndexKind, budget: &IndexReadBudget) -> Result<IndexDetail, String> {
    inspect_index_stream(
        &mut Cursor::new(bytes),
        bytes.len() as u64,
        &IndexStreamRequest {
            offset: 0,
            stored_length: bytes.len() as u64,
            kind,
            compression: CompressionKind::None,
            block_size: 256 * 1024,
        },
        budget,
        &mut || Ok(()),
    )
}

#[test]
fn all_admitted_codecs_preserve_exact_index_evidence() {
    for compression in [
        CompressionKind::None,
        CompressionKind::Zlib,
        CompressionKind::Snappy,
        CompressionKind::Lz4,
        CompressionKind::Zstd,
    ] {
        let (bytes, requests) = fixtures::indexed_orc(compression);
        assert_eq!(bytes, fixtures::indexed_orc(compression).0);
        for request in requests {
            let detail = inspect_index_stream(
                &mut Cursor::new(&bytes),
                bytes.len() as u64,
                &request,
                &IndexReadBudget::default(),
                &mut || Ok(()),
            )
            .unwrap();
            assert_eq!(detail.source_bytes, request.stored_length);
            match detail.payload {
                IndexPayload::RowIndex(index) => {
                    assert_eq!(index, fixtures::row_index_for(compression))
                }
                IndexPayload::BloomFilter { index, summaries } => {
                    let utf8 = request.kind == IndexKind::BloomFilterUtf8;
                    assert_eq!(index, fixtures::bloom(utf8));
                    assert_eq!(summaries.len(), 2);
                    assert_eq!(summaries[0].num_hash_functions, Some(3));
                    assert_eq!(summaries[0].word_bit_count, if utf8 { 0 } else { 64 });
                    assert_eq!(summaries[0].word_set_bits, if utf8 { 0 } else { 2 });
                    assert_eq!(summaries[0].utf8_bit_count, utf8.then_some(8));
                    assert_eq!(summaries[0].utf8_set_bits, utf8.then_some(2));
                }
            }
        }
    }
}

#[test]
fn byte_and_retained_budgets_accept_exact_and_refuse_one_smaller() {
    for compression in [
        CompressionKind::None,
        CompressionKind::Zlib,
        CompressionKind::Snappy,
        CompressionKind::Lz4,
        CompressionKind::Zstd,
    ] {
        let (bytes, requests) = fixtures::indexed_orc(compression);
        for request in requests {
            let inspect = |budget: &IndexReadBudget| {
                inspect_index_stream(
                    &mut Cursor::new(&bytes),
                    bytes.len() as u64,
                    &request,
                    budget,
                    &mut || Ok(()),
                )
            };
            let detail = inspect(&IndexReadBudget::default()).unwrap();
            let budget = IndexReadBudget {
                max_stored_bytes: detail.source_bytes,
                max_decoded_bytes: detail.decoded_bytes,
                max_protobuf_bytes: detail.protobuf_bytes,
                max_retained_bytes: detail.retained_bytes(),
                ..Default::default()
            };
            inspect(&budget).unwrap();
            let mut less = budget.clone();
            less.max_stored_bytes -= 1;
            assert!(inspect(&less).unwrap_err().contains("stored/source"));
            let mut less = budget.clone();
            less.max_decoded_bytes -= 1;
            assert!(inspect(&less).is_err());
            let mut less = budget.clone();
            less.max_protobuf_bytes -= 1;
            assert!(inspect(&less).unwrap_err().contains("protobuf-allocation"));
            let mut less = budget.clone();
            less.max_retained_bytes -= 1;
            assert!(inspect(&less).unwrap_err().contains("retained"));
        }
    }
}

#[test]
fn fixed_index_working_policy_is_separate_from_job_retention() {
    let budget = IndexReadBudget::default();
    assert_eq!(
        budget.working_bytes_upper_bound().unwrap(),
        72 * 1024 * 1024
    );
    assert!(
        IndexReadBudget {
            max_protobuf_bytes: 128 * 1024 * 1024 + 1,
            ..budget
        }
        .working_bytes_upper_bound()
        .is_err()
    );
}

#[test]
fn entry_position_bitmap_and_text_limits_are_preflighted() {
    let bytes = fixtures::row_index().encode_to_vec();
    let budget = IndexReadBudget {
        max_entries: 2,
        max_positions_per_entry: 2,
        max_positions: 4,
        ..Default::default()
    };
    open(&bytes, IndexKind::RowIndex, &budget).unwrap();
    for smaller in [
        IndexReadBudget {
            max_entries: 1,
            ..budget.clone()
        },
        IndexReadBudget {
            max_positions_per_entry: 1,
            ..budget.clone()
        },
        IndexReadBudget {
            max_positions: 3,
            ..budget.clone()
        },
    ] {
        assert!(open(&bytes, IndexKind::RowIndex, &smaller).is_err());
    }
    for utf8 in [false, true] {
        let bytes = fixtures::bloom(utf8).encode_to_vec();
        let budget = IndexReadBudget {
            max_bitmap_bytes: if utf8 { 2 } else { 16 },
            ..Default::default()
        };
        open(&bytes, IndexKind::BloomFilter, &budget).unwrap();
        assert!(
            open(
                &bytes,
                IndexKind::BloomFilter,
                &IndexReadBudget {
                    max_bitmap_bytes: budget.max_bitmap_bytes - 1,
                    ..budget
                }
            )
            .unwrap_err()
            .contains("bitmap")
        );
    }
    let mut index = fixtures::row_index();
    index.entry[0]
        .statistics
        .as_mut()
        .unwrap()
        .string_statistics = Some(proto::StringStatistics {
        minimum: Some("猫".into()),
        ..Default::default()
    });
    let budget = IndexReadBudget {
        max_string_bytes: 3,
        ..Default::default()
    };
    open(&index.encode_to_vec(), IndexKind::RowIndex, &budget).unwrap();
    assert!(
        open(
            &index.encode_to_vec(),
            IndexKind::RowIndex,
            &IndexReadBudget {
                max_string_bytes: 2,
                ..budget
            }
        )
        .is_err()
    );
}

#[test]
fn missing_statistics_hashes_and_both_bitmap_encodings_are_preserved() {
    let index = proto::RowIndex {
        entry: vec![proto::RowIndexEntry {
            positions: vec![],
            statistics: None,
        }],
    };
    let result = open(
        &index.encode_to_vec(),
        IndexKind::RowIndex,
        &Default::default(),
    )
    .unwrap();
    assert!(matches!(result.payload, IndexPayload::RowIndex(value) if value == index));
    let bloom = proto::BloomFilterIndex {
        bloom_filter: vec![proto::BloomFilter {
            num_hash_functions: None,
            bitset: vec![u64::MAX],
            utf8bitset: Some(vec![0, 255]),
        }],
    };
    let result = open(
        &bloom.encode_to_vec(),
        IndexKind::BloomFilterUtf8,
        &Default::default(),
    )
    .unwrap();
    let IndexPayload::BloomFilter { index, summaries } = result.payload else {
        panic!("wrong kind")
    };
    assert_eq!(index, bloom);
    assert_eq!(summaries[0].num_hash_functions, None);
    assert_eq!(summaries[0].word_set_bits, 64);
    assert_eq!(summaries[0].utf8_bit_count, Some(16));
    assert_eq!(summaries[0].utf8_set_bits, Some(8));
}

#[test]
fn malformed_lengths_keys_repeated_fields_and_floods_fail() {
    for bytes in [
        &[0x0a, 0x80][..],
        &[0x0b][..],
        &[0x0a, 0x02, 0x08, 0x80][..],
        &[0x0a, 0x02, 0x12, 0x01][..],
    ] {
        assert!(open(bytes, IndexKind::RowIndex, &Default::default()).is_err());
    }
    // BloomFilter hash function is singular; duplicate scalar is refused.
    assert!(
        open(
            &[0x0a, 4, 8, 1, 8, 2],
            IndexKind::BloomFilter,
            &Default::default()
        )
        .is_err()
    );
    // Packed fixed64 is supported by Prost; its length must be divisible by8.
    assert!(
        open(
            &[0x0a, 3, 0x12, 1, 0],
            IndexKind::BloomFilter,
            &Default::default()
        )
        .is_err()
    );
    let flood = [0x0a, 0].repeat(10);
    assert!(
        open(
            &flood,
            IndexKind::RowIndex,
            &IndexReadBudget {
                max_entries: 9,
                ..Default::default()
            }
        )
        .is_err()
    );
    let bytes = fixtures::row_index().encode_to_vec();
    for length in 1..bytes.len() {
        // Some protobuf prefixes are complete smaller indexes; malformed
        // framing is checked rather than assuming every prefix is invalid.
        let _ = open(&bytes[..length], IndexKind::RowIndex, &Default::default());
    }
}

#[test]
fn packed_and_unpacked_wire_encodings_have_identical_positions_and_words() {
    let packed_positions = [0x0a, 4, 0x0a, 2, 1, 2];
    let unpacked_positions = [0x0a, 4, 0x08, 1, 0x08, 2];
    let a = open(&packed_positions, IndexKind::RowIndex, &Default::default()).unwrap();
    let b = open(
        &unpacked_positions,
        IndexKind::RowIndex,
        &Default::default(),
    )
    .unwrap();
    assert!(
        matches!((a.payload,b.payload), (IndexPayload::RowIndex(a),IndexPayload::RowIndex(b)) if a==b)
    );
    let packed_words = [0x0a, 10, 0x12, 8, 1, 0, 0, 0, 0, 0, 0, 0];
    let unpacked_words = [0x0a, 9, 0x11, 1, 0, 0, 0, 0, 0, 0, 0];
    let a = open(&packed_words, IndexKind::BloomFilter, &Default::default()).unwrap();
    let b = open(&unpacked_words, IndexKind::BloomFilter, &Default::default()).unwrap();
    assert!(
        matches!((a.payload,b.payload), (IndexPayload::BloomFilter{index:a,..},IndexPayload::BloomFilter{index:b,..}) if a==b)
    );
}

#[test]
fn statistics_32_bit_fields_refuse_lossy_protobuf_narrowing() {
    fn varint(mut value: u64) -> Vec<u8> {
        let mut bytes = Vec::new();
        while value >= 128 {
            bytes.push(value as u8 | 128);
            value >>= 7;
        }
        bytes.push(value as u8);
        bytes
    }
    fn message(tag: u8, body: Vec<u8>) -> Vec<u8> {
        let mut bytes = vec![tag];
        bytes.extend(varint(body.len() as u64));
        bytes.extend(body);
        bytes
    }
    let statistics = |statistic_tag, field_tag, raw| {
        let mut scalar = vec![field_tag];
        scalar.extend(varint(raw));
        message(0x0a, message(0x12, message(statistic_tag, scalar)))
    };
    for field in [5, 6] {
        for expected in [0, 1, i32::MAX, -1, i32::MIN] {
            let bytes = statistics(0x4a, field << 3, i64::from(expected) as u64);
            let detail = open(&bytes, IndexKind::RowIndex, &Default::default()).unwrap();
            let IndexPayload::RowIndex(index) = detail.payload else {
                panic!("wrong index kind")
            };
            let timestamp = index.entry[0]
                .statistics
                .as_ref()
                .unwrap()
                .timestamp_statistics
                .as_ref()
                .unwrap();
            assert_eq!(
                if field == 5 {
                    timestamp.minimum_nanos
                } else {
                    timestamp.maximum_nanos
                },
                Some(expected)
            );
        }
        for raw in [
            i32::MAX as u64 + 1,
            1_u64 << 32,
            (i64::from(i32::MIN) - 1) as u64,
        ] {
            let error = open(
                &statistics(0x4a, field << 3, raw),
                IndexKind::RowIndex,
                &Default::default(),
            )
            .unwrap_err();
            assert!(error.contains("int32 scalar exceeds its signed width"));
        }
    }
    // Date is sint32 rather than int32: ZigZag's complete u32 range maps
    // losslessly to signed dates, including both extremes and negative one.
    for field in [1, 2] {
        for (raw, expected) in [
            (0, 0),
            (1, -1),
            (u64::from(u32::MAX) - 1, i32::MAX),
            (u64::from(u32::MAX), i32::MIN),
        ] {
            let detail = open(
                &statistics(0x3a, field << 3, raw),
                IndexKind::RowIndex,
                &Default::default(),
            )
            .unwrap();
            let IndexPayload::RowIndex(index) = detail.payload else {
                panic!("wrong index kind")
            };
            let date = index.entry[0]
                .statistics
                .as_ref()
                .unwrap()
                .date_statistics
                .as_ref()
                .unwrap();
            assert_eq!(
                if field == 1 {
                    date.minimum
                } else {
                    date.maximum
                },
                Some(expected)
            );
        }
        assert!(
            open(
                &statistics(0x3a, field << 3, u64::from(u32::MAX) + 1),
                IndexKind::RowIndex,
                &Default::default(),
            )
            .is_err()
        );
    }
    for (raw, valid) in [
        (u64::from(u32::MAX), true),
        (u64::from(u32::MAX) + 1, false),
    ] {
        let mut scalar = vec![0x08];
        scalar.extend(varint(raw));
        let result = open(
            &message(0x0a, scalar),
            IndexKind::BloomFilter,
            &Default::default(),
        );
        assert_eq!(result.is_ok(), valid);
        if let Ok(detail) = result {
            let IndexPayload::BloomFilter { index, .. } = detail.payload else {
                panic!("wrong index kind")
            };
            assert_eq!(index.bloom_filter[0].num_hash_functions, Some(u32::MAX));
        }
    }
}

struct RejectIo;
impl Read for RejectIo {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        panic!("read was not admitted")
    }
}
impl Seek for RejectIo {
    fn seek(&mut self, _: SeekFrom) -> std::io::Result<u64> {
        panic!("seek was not admitted")
    }
}

#[test]
fn extents_codec_policy_and_limits_are_checked_before_source_io() {
    let request = IndexStreamRequest {
        offset: 0,
        stored_length: 1,
        kind: IndexKind::RowIndex,
        compression: CompressionKind::None,
        block_size: 0,
    };
    for invalid in [
        IndexStreamRequest {
            offset: u64::MAX,
            ..request.clone()
        },
        IndexStreamRequest {
            offset: 1,
            ..request.clone()
        },
        IndexStreamRequest {
            compression: CompressionKind::Lzo,
            ..request.clone()
        },
        IndexStreamRequest {
            compression: CompressionKind::Zstd,
            ..request.clone()
        },
    ] {
        assert!(
            inspect_index_stream(&mut RejectIo, 1, &invalid, &Default::default(), &mut || Ok(
                ()
            ))
            .is_err()
        );
    }
    assert!(
        inspect_index_stream(
            &mut RejectIo,
            1,
            &request,
            &IndexReadBudget {
                max_stored_bytes: 0,
                ..Default::default()
            },
            &mut || Ok(())
        )
        .is_err()
    );
    assert!(
        inspect_index_stream(
            &mut RejectIo,
            1,
            &request,
            &IndexReadBudget {
                max_entries: usize::MAX,
                ..Default::default()
            },
            &mut || Ok(())
        )
        .is_err()
    );
}

#[test]
fn short_reads_are_counted_and_source_requests_stay_within_64k() {
    struct ShortSource {
        cursor: Cursor<Vec<u8>>,
        delivered: u64,
        largest_request: usize,
    }
    impl Read for ShortSource {
        fn read(&mut self, destination: &mut [u8]) -> std::io::Result<usize> {
            self.largest_request = self.largest_request.max(destination.len());
            let limit = destination.len().min(33);
            let count = self.cursor.read(&mut destination[..limit])?;
            self.delivered += count as u64;
            Ok(count)
        }
    }
    impl Seek for ShortSource {
        fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
            self.cursor.seek(position)
        }
    }
    // Unknown bytes are skipped, so a large source extent does not imply
    // materializing a large vector or pretending those fields are statistics.
    let mut bytes = fixtures::row_index().encode_to_vec();
    bytes.extend_from_slice(&[0x7a, 0x80, 0x80, 0x08]);
    bytes.resize(bytes.len() + 131_072, 0);
    let length = bytes.len() as u64;
    let mut source = ShortSource {
        cursor: Cursor::new(bytes),
        delivered: 0,
        largest_request: 0,
    };
    let detail = inspect_index_stream(
        &mut source,
        length,
        &IndexStreamRequest {
            offset: 0,
            stored_length: length,
            kind: IndexKind::RowIndex,
            compression: CompressionKind::None,
            block_size: 0,
        },
        &Default::default(),
        &mut || Ok(()),
    )
    .unwrap();
    assert_eq!(detail.source_bytes, length);
    assert_eq!(source.delivered, length);
    assert_eq!(source.largest_request, 64 * 1024);
    source.cursor = Cursor::new(vec![0]);
    assert!(
        inspect_index_stream(
            &mut source,
            2,
            &IndexStreamRequest {
                offset: 0,
                stored_length: 2,
                kind: IndexKind::RowIndex,
                compression: CompressionKind::None,
                block_size: 0,
            },
            &Default::default(),
            &mut || Ok(())
        )
        .unwrap_err()
        .contains("source ended")
    );
}

#[test]
fn nonfinite_and_unknown_statistics_remain_honest_known_field_evidence() {
    let mut index = fixtures::row_index();
    index.entry[0]
        .statistics
        .as_mut()
        .unwrap()
        .double_statistics = Some(proto::DoubleStatistics {
        minimum: Some(f64::NEG_INFINITY),
        maximum: Some(f64::INFINITY),
        sum: Some(f64::NAN),
    });
    let detail = open(
        &index.encode_to_vec(),
        IndexKind::RowIndex,
        &Default::default(),
    )
    .unwrap();
    let IndexPayload::RowIndex(index) = detail.payload else {
        panic!("wrong index kind")
    };
    let stats = index.entry[0]
        .statistics
        .as_ref()
        .unwrap()
        .double_statistics
        .as_ref()
        .unwrap();
    assert_eq!(stats.minimum, Some(f64::NEG_INFINITY));
    assert_eq!(stats.maximum, Some(f64::INFINITY));
    assert!(stats.sum.unwrap().is_nan());
    // RowIndexEntry.statistics is present, containing only future field13.
    let detail = open(
        &[0x0a, 4, 0x12, 2, 0x68, 1],
        IndexKind::RowIndex,
        &Default::default(),
    )
    .unwrap();
    let IndexPayload::RowIndex(index) = detail.payload else {
        panic!("wrong index kind")
    };
    assert_eq!(
        index.entry[0].statistics,
        Some(proto::ColumnStatistics::default())
    );
}

#[test]
fn cancellation_at_every_checkpoint_prevents_publication() {
    for compression in [
        CompressionKind::None,
        CompressionKind::Zlib,
        CompressionKind::Snappy,
        CompressionKind::Lz4,
        CompressionKind::Zstd,
    ] {
        let (bytes, requests) = fixtures::indexed_orc(compression);
        for request in requests {
            let mut count = 0;
            inspect_index_stream(
                &mut Cursor::new(&bytes),
                bytes.len() as u64,
                &request,
                &Default::default(),
                &mut || {
                    count += 1;
                    Ok(())
                },
            )
            .unwrap();
            for stop in 1..=count {
                let mut step = 0;
                let error = inspect_index_stream(
                    &mut Cursor::new(&bytes),
                    bytes.len() as u64,
                    &request,
                    &Default::default(),
                    &mut || {
                        step += 1;
                        if step == stop {
                            Err("cancelled sentinel".into())
                        } else {
                            Ok(())
                        }
                    },
                )
                .unwrap_err();
                assert_eq!(error, "cancelled sentinel");
            }
        }
    }
}

#[test]
fn fixture_stream_requests_match_the_complete_capture_directory() {
    for compression in [
        CompressionKind::None,
        CompressionKind::Zlib,
        CompressionKind::Snappy,
        CompressionKind::Lz4,
        CompressionKind::Zstd,
    ] {
        let (bytes, requests) = fixtures::indexed_orc(compression);
        let inspection = crate::inspect(
            &mut Cursor::new(&bytes),
            bytes.len() as u64,
            &crate::OrcOpenBudget::default(),
            &mut || Ok(()),
        )
        .unwrap();
        assert_eq!(inspection.total_rows, 2);
        assert_eq!(inspection.stripes.len(), 1);
        for (stream, request) in inspection.stripes[0].streams.iter().zip(&requests) {
            assert_eq!(stream.offset, request.offset);
            assert_eq!(stream.length, request.stored_length);
        }
        assert_eq!(inspection.stripes[0].streams[3].kind, "DATA");
        let capture = crate::inspect_for_rows(
            &mut Cursor::new(&bytes),
            bytes.len() as u64,
            &crate::OrcOpenBudget::default(),
            &mut || Ok(()),
        )
        .unwrap();
        let rows = capture
            .binding
            .unwrap()
            .reader(bytes::Bytes::from(bytes), 2, std::sync::Arc::new(|| Ok(())))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let values = rows[0]
            .column(0)
            .as_any()
            .downcast_ref::<arrow_array::Int64Array>()
            .unwrap();
        assert_eq!(values.values().as_ref(), [1, 2]);
    }
}
