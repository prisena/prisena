//! Adversarial checks for the maintained bounded entry point.

#[cfg(test)]
mod tests {
    use arrow::array::{
        Array, Decimal128Array, Int64Array, ListArray, MapArray, StringArray, StructArray,
        TimestampNanosecondArray,
    };
    use bytes::Bytes;
    use orc_rust::{
        bounded::{BoundedArrowReader, CheckedMetadata, Checkpoint, ReaderLimits},
        proto::{self, CompressionKind, stream::Kind},
    };
    use prost::Message;
    use std::{
        io::Write,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    fn ty(kind: i32, children: &[u32], names: &[&str]) -> proto::Type {
        proto::Type {
            kind: Some(kind),
            subtypes: children.to_vec(),
            field_names: names.iter().map(|v| v.to_string()).collect(),
            ..Default::default()
        }
    }
    fn varint(mut value: u128, output: &mut Vec<u8>) {
        while value > 127 {
            output.push(value as u8 | 128);
            value >>= 7;
        }
        output.push(value as u8);
    }
    fn unsigned(values: &[u64]) -> Vec<u8> {
        assert!(!values.is_empty() && values.len() <= 128);
        let mut output = vec![(256 - values.len()) as u8];
        for &value in values {
            varint(value.into(), &mut output);
        }
        output
    }
    fn signed(values: &[i64]) -> Vec<u8> {
        unsigned(
            &values
                .iter()
                .map(|v| ((v << 1) ^ (v >> 63)) as u64)
                .collect::<Vec<_>>(),
        )
    }
    fn compressed(bytes: &[u8], kind: CompressionKind) -> Vec<u8> {
        let encoded = match kind {
            CompressionKind::None => return bytes.to_vec(),
            CompressionKind::Zlib => {
                let mut writer =
                    flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
                writer.write_all(bytes).unwrap();
                writer.finish().unwrap()
            }
            CompressionKind::Snappy => snap::raw::Encoder::new().compress_vec(bytes).unwrap(),
            CompressionKind::Lz4 => lz4_flex::block::compress(bytes),
            CompressionKind::Zstd => zstd::encode_all(bytes, 1).unwrap(),
            _ => unreachable!(),
        };
        let mut output = ((encoded.len() as u32) << 1).to_le_bytes()[..3].to_vec();
        output.extend(encoded);
        output
    }
    struct Fixture {
        bytes: Bytes,
        ps: proto::PostScript,
        footer: proto::Footer,
        stripe: proto::StripeFooter,
    }
    impl Fixture {
        fn rewrap_metadata(mut self) -> Self {
            let codec = CompressionKind::try_from(self.ps.compression.unwrap()).unwrap();
            let data_end = (self.footer.stripes[0].offset.unwrap()
                + self.footer.stripes[0].data_length.unwrap()) as usize;
            let mut bytes = self.bytes[..data_end].to_vec();
            let stripe = compressed(&self.stripe.encode_to_vec(), codec);
            self.footer.stripes[0].footer_length = Some(stripe.len() as u64);
            bytes.extend(stripe);
            self.footer.content_length = Some(bytes.len() as u64);
            let footer = compressed(&self.footer.encode_to_vec(), codec);
            self.ps.footer_length = Some(footer.len() as u64);
            bytes.extend(footer);
            let ps = self.ps.encode_to_vec();
            bytes.extend_from_slice(&ps);
            bytes.push(ps.len() as u8);
            self.bytes = bytes.into();
            self
        }
        fn checked(&self, limits: &ReaderLimits) -> Arc<CheckedMetadata> {
            Arc::new(
                CheckedMetadata::try_new(
                    self.bytes.len() as u64,
                    self.ps.clone(),
                    self.footer.clone(),
                    vec![self.stripe.clone()],
                    limits,
                )
                .unwrap(),
            )
        }
        fn reader(&self, limits: ReaderLimits) -> BoundedArrowReader<Bytes> {
            BoundedArrowReader::try_new(
                self.bytes.clone(),
                self.checked(&limits),
                limits,
                Arc::new(|| Ok(())),
            )
            .unwrap()
        }
    }
    fn fixture(
        types: Vec<proto::Type>,
        streams: Vec<(u32, Kind, Vec<u8>)>,
        rows: u64,
        codec: CompressionKind,
        encodings: Option<Vec<proto::ColumnEncoding>>,
    ) -> Fixture {
        let mut bytes = b"ORC".to_vec();
        let mut directory = Vec::new();
        for (column, kind, data) in streams {
            let data = compressed(&data, codec);
            directory.push(proto::Stream {
                kind: Some(kind as i32),
                column: Some(column),
                length: Some(data.len() as u64),
            });
            bytes.extend(data);
        }
        let data_length = (bytes.len() - 3) as u64;
        let stripe = proto::StripeFooter {
            streams: directory,
            columns: encodings.unwrap_or_else(|| {
                vec![
                    proto::ColumnEncoding {
                        kind: Some(0),
                        ..Default::default()
                    };
                    types.len()
                ]
            }),
            writer_timezone: Some("UTC".into()),
            ..Default::default()
        };
        let stripe_bytes = compressed(&stripe.encode_to_vec(), codec);
        bytes.extend_from_slice(&stripe_bytes);
        let footer = proto::Footer {
            header_length: Some(3),
            content_length: Some(bytes.len() as u64),
            types,
            stripes: vec![proto::StripeInformation {
                offset: Some(3),
                index_length: Some(0),
                data_length: Some(data_length),
                footer_length: Some(stripe_bytes.len() as u64),
                number_of_rows: Some(rows),
                ..Default::default()
            }],
            number_of_rows: Some(rows),
            ..Default::default()
        };
        let footer_bytes = compressed(&footer.encode_to_vec(), codec);
        let ps = proto::PostScript {
            version: vec![0, 12],
            compression: Some(codec as i32),
            compression_block_size: Some(256 * 1024),
            footer_length: Some(footer_bytes.len() as u64),
            metadata_length: Some(0),
            magic: Some("ORC".into()),
            ..Default::default()
        };
        bytes.extend(footer_bytes);
        let ps_bytes = ps.encode_to_vec();
        bytes.extend_from_slice(&ps_bytes);
        bytes.push(ps_bytes.len() as u8);
        Fixture {
            bytes: bytes.into(),
            ps,
            footer,
            stripe,
        }
    }
    fn integers(codec: CompressionKind) -> Fixture {
        fixture(
            vec![ty(12, &[1], &["id"]), ty(4, &[], &[])],
            vec![(1, Kind::Data, signed(&[1, 2, 3, 4]))],
            4,
            codec,
            None,
        )
    }
    fn strings(lengths: &[u64], bytes: &[u8]) -> Fixture {
        fixture(
            vec![ty(12, &[1], &["text"]), ty(7, &[], &[])],
            vec![
                (1, Kind::Length, unsigned(lengths)),
                (1, Kind::Data, bytes.to_vec()),
            ],
            lengths.len() as u64,
            CompressionKind::None,
            None,
        )
    }

    #[test]
    fn every_codec_streams_exact_rows_in_small_consistent_batches() {
        for codec in [
            CompressionKind::None,
            CompressionKind::Zlib,
            CompressionKind::Snappy,
            CompressionKind::Lz4,
            CompressionKind::Zstd,
        ] {
            let fixture = integers(codec);
            let limits = ReaderLimits {
                batch_rows: 2,
                ..Default::default()
            };
            let mut reader = fixture.reader(limits);
            let schema = reader.schema();
            let mut values = Vec::new();
            for batch in reader.by_ref() {
                let batch = batch.unwrap();
                assert!(batch.num_rows() <= 2);
                assert_eq!(batch.schema(), schema);
                values.extend_from_slice(
                    batch
                        .column(0)
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap()
                        .values(),
                );
            }
            assert_eq!(values, vec![1, 2, 3, 4]);
            assert!(reader.next().is_none());
        }
    }
    #[test]
    fn each_codec_enforces_exact_and_one_smaller_decoded_stream_and_stripe_limits() {
        for codec in [
            CompressionKind::None,
            CompressionKind::Zlib,
            CompressionKind::Snappy,
            CompressionKind::Lz4,
            CompressionKind::Zstd,
        ] {
            let fixture = integers(codec);
            let decoded = signed(&[1, 2, 3, 4]).len();
            let exact = ReaderLimits {
                max_decoded_stream_bytes: decoded,
                max_decoded_stripe_bytes: decoded,
                ..Default::default()
            };
            assert!(fixture.reader(exact).next().unwrap().is_ok());
            for limits in [
                ReaderLimits {
                    max_decoded_stream_bytes: decoded - 1,
                    ..Default::default()
                },
                ReaderLimits {
                    max_decoded_stripe_bytes: decoded - 1,
                    ..Default::default()
                },
            ] {
                let mut reader = fixture.reader(limits);
                assert!(reader.next().unwrap().is_err());
                assert!(reader.next().is_none());
            }
        }
    }
    #[test]
    fn stored_stream_caps_bind_before_source_access() {
        let fixture = integers(CompressionKind::None);
        let length = fixture.stripe.streams[0].length.unwrap() as usize;
        let exact = ReaderLimits {
            max_stored_stream_bytes: length,
            max_stored_stripe_bytes: length,
            ..Default::default()
        };
        assert!(fixture.reader(exact).next().unwrap().is_ok());
        for limits in [
            ReaderLimits {
                max_stored_stream_bytes: length - 1,
                ..Default::default()
            },
            ReaderLimits {
                max_stored_stripe_bytes: length - 1,
                ..Default::default()
            },
        ] {
            assert!(
                CheckedMetadata::try_new(
                    fixture.bytes.len() as u64,
                    fixture.ps.clone(),
                    fixture.footer.clone(),
                    vec![fixture.stripe.clone()],
                    &limits
                )
                .is_err()
            );
        }
    }
    #[test]
    fn nullability_errors_propagate_and_nullable_strings_keep_values() {
        let fixture = fixture(
            vec![ty(12, &[1], &["text"]), ty(7, &[], &[])],
            vec![
                (1, Kind::Present, vec![255, 0b1010_0000]),
                (1, Kind::Length, unsigned(&[3, 4])),
                (1, Kind::Data, b"catowl!".to_vec()),
            ],
            3,
            CompressionKind::None,
            None,
        );
        let batch = fixture
            .reader(ReaderLimits::default())
            .next()
            .unwrap()
            .unwrap();
        let values = batch
            .column(0)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        assert_eq!(
            values.iter().collect::<Vec<_>>(),
            vec![Some("cat"), None, Some("owl!")]
        );
        let malformed = self::fixture(
            vec![ty(12, &[1], &["id"]), ty(4, &[], &[])],
            vec![
                (1, Kind::Present, vec![255]),
                (1, Kind::Data, signed(&[1, 2, 3])),
            ],
            3,
            CompressionKind::None,
            None,
        );
        assert!(
            malformed
                .reader(ReaderLimits::default())
                .next()
                .unwrap()
                .is_err()
        );
    }
    #[test]
    fn nested_nullable_struct_list_map_decode_with_bounded_children() {
        let types = vec![
            ty(12, &[1], &["nested"]),
            ty(12, &[2, 4], &["list", "map"]),
            ty(10, &[3], &[]),
            ty(4, &[], &[]),
            ty(11, &[5, 6], &[]),
            ty(7, &[], &[]),
            ty(4, &[], &[]),
        ];
        let fixture = fixture(
            types,
            vec![
                (1, Kind::Present, vec![255, 0b1000_0000]),
                (2, Kind::Length, unsigned(&[2])),
                (3, Kind::Data, signed(&[4, 5])),
                (4, Kind::Length, unsigned(&[1])),
                (5, Kind::Length, unsigned(&[1])),
                (5, Kind::Data, b"a".to_vec()),
                (6, Kind::Data, signed(&[9])),
            ],
            2,
            CompressionKind::None,
            None,
        );
        let batch = fixture
            .reader(ReaderLimits::default())
            .next()
            .unwrap()
            .unwrap();
        let nested = batch
            .column(0)
            .as_any()
            .downcast_ref::<StructArray>()
            .unwrap();
        assert!(nested.is_null(1));
        let list = nested
            .column(0)
            .as_any()
            .downcast_ref::<ListArray>()
            .unwrap();
        assert_eq!(list.value_length(0), 2);
        let map = nested
            .column(1)
            .as_any()
            .downcast_ref::<MapArray>()
            .unwrap();
        assert_eq!(map.value_length(0), 1);
    }
    #[test]
    fn decimal_and_timestamp_native_values_survive_checked_decoding() {
        let mut decimal = ty(14, &[], &[]);
        decimal.precision = Some(10);
        decimal.scale = Some(2);
        let types = vec![
            ty(12, &[1, 2, 3], &["decimal", "timestamp", "instant"]),
            decimal,
            ty(9, &[], &[]),
            ty(18, &[], &[]),
        ];
        let mut decimal_data = Vec::new();
        for value in [12345_i128, -678] {
            varint(((value << 1) ^ (value >> 127)) as u128, &mut decimal_data);
        }
        let fixture = fixture(
            types,
            vec![
                (1, Kind::Data, decimal_data),
                (1, Kind::Secondary, signed(&[2, 2])),
                (2, Kind::Data, signed(&[0, 1])),
                (2, Kind::Secondary, unsigned(&[0, 0])),
                (3, Kind::Data, signed(&[0, 1])),
                (3, Kind::Secondary, unsigned(&[0, 0])),
            ],
            2,
            CompressionKind::None,
            None,
        );
        let batch = fixture
            .reader(ReaderLimits::default())
            .next()
            .unwrap()
            .unwrap();
        assert_eq!(
            batch
                .column(0)
                .as_any()
                .downcast_ref::<Decimal128Array>()
                .unwrap()
                .values(),
            &[12345, -678]
        );
        for index in [1, 2] {
            assert_eq!(
                batch
                    .column(index)
                    .as_any()
                    .downcast_ref::<TimestampNanosecondArray>()
                    .unwrap()
                    .values(),
                &[1_420_070_400_000_000_000, 1_420_070_401_000_000_000]
            );
        }
    }
    #[test]
    fn negative_huge_and_overflowing_encoded_lengths_fail_before_allocating() {
        for lengths in [vec![u64::MAX], vec![i64::MAX as u64], vec![1, u64::MAX]] {
            let fixture = strings(&lengths, b"a");
            let limits = ReaderLimits {
                batch_rows: 1,
                ..Default::default()
            };
            let mut reader = fixture.reader(limits);
            if lengths.len() == 2 {
                assert!(reader.next().unwrap().is_ok());
            }
            assert!(reader.next().unwrap().is_err());
            assert!(reader.next().is_none());
            assert!(reader.next().is_none());
        }
    }
    #[test]
    fn list_child_count_is_checked_before_child_decoder_allocation() {
        let fixture = fixture(
            vec![ty(12, &[1], &["list"]), ty(10, &[2], &[]), ty(4, &[], &[])],
            vec![
                (1, Kind::Length, unsigned(&[1_000_000_000])),
                (2, Kind::Data, signed(&[1])),
            ],
            1,
            CompressionKind::None,
            None,
        );
        assert!(
            fixture
                .reader(ReaderLimits::default())
                .next()
                .unwrap()
                .is_err()
        );
    }
    #[test]
    fn string_value_and_aggregate_batch_caps_are_checked_before_data_allocation() {
        let fixture = strings(&[8], b"12345678");
        let exact = ReaderLimits {
            max_value_bytes: 8,
            max_batch_bytes: 80,
            ..Default::default()
        };
        assert!(fixture.reader(exact).next().unwrap().is_ok());
        for limits in [
            ReaderLimits {
                max_value_bytes: 7,
                ..Default::default()
            },
            ReaderLimits {
                max_batch_bytes: 79,
                ..Default::default()
            },
        ] {
            assert!(fixture.reader(limits).next().unwrap().is_err());
        }
    }
    fn dictionary() -> Fixture {
        fixture(
            vec![ty(12, &[1], &["dictionary"]), ty(7, &[], &[])],
            vec![
                (1, Kind::Length, unsigned(&[1, 2])),
                (1, Kind::DictionaryData, b"abb".to_vec()),
                (1, Kind::Data, unsigned(&[0, 1, 1])),
            ],
            3,
            CompressionKind::None,
            Some(vec![
                proto::ColumnEncoding {
                    kind: Some(0),
                    ..Default::default()
                },
                proto::ColumnEncoding {
                    kind: Some(1),
                    dictionary_size: Some(2),
                    ..Default::default()
                },
            ]),
        )
    }
    #[test]
    fn dictionaries_admit_entry_bytes_and_expansion_under_separate_limits() {
        let fixture = dictionary();
        let batch = fixture
            .reader(ReaderLimits::default())
            .next()
            .unwrap()
            .unwrap();
        assert_eq!(
            batch
                .column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap()
                .iter()
                .collect::<Vec<_>>(),
            vec![Some("a"), Some("bb"), Some("bb")]
        );
        let limits = ReaderLimits {
            max_dictionary_entries: 1,
            ..Default::default()
        };
        assert!(
            CheckedMetadata::try_new(
                fixture.bytes.len() as u64,
                fixture.ps.clone(),
                fixture.footer.clone(),
                vec![fixture.stripe.clone()],
                &limits
            )
            .is_err()
        );
        let small = ReaderLimits {
            max_dictionary_retained_bytes: 133,
            ..Default::default()
        };
        assert!(
            CheckedMetadata::try_new(
                fixture.bytes.len() as u64,
                fixture.ps.clone(),
                fixture.footer.clone(),
                vec![fixture.stripe.clone()],
                &small
            )
            .is_err()
        );
        for limits in [
            ReaderLimits {
                max_dictionary_bytes: 2,
                ..Default::default()
            },
            ReaderLimits {
                max_batch_bytes: 201,
                ..Default::default()
            },
        ] {
            assert!(fixture.reader(limits).next().unwrap().is_err());
        }
    }
    #[test]
    fn cancellation_returns_one_error_and_stops_without_later_reads() {
        let fixture = integers(CompressionKind::Zstd);
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let checkpoint: Checkpoint = Arc::new(move || {
            if count.fetch_add(1, Ordering::Relaxed) > 3 {
                Err(std::io::Error::other("canceled"))
            } else {
                Ok(())
            }
        });
        let limits = ReaderLimits::default();
        let mut reader = BoundedArrowReader::try_new(
            fixture.bytes.clone(),
            fixture.checked(&limits),
            limits,
            checkpoint,
        )
        .unwrap();
        assert!(reader.next().unwrap().is_err());
        let before = calls.load(Ordering::Relaxed);
        assert!(reader.next().is_none());
        assert_eq!(calls.load(Ordering::Relaxed), before);
    }
    #[test]
    fn malformed_rle_delta_and_patch_headers_return_errors_without_panics() {
        for encoded in [
            vec![0xc2, 0, 0, 0],
            vec![0xc0, 1, 1, 255, 255, 255, 255, 255, 255, 255, 255, 255, 1],
            vec![0x80, 0, 0, 0],
            vec![0xbe, 0, 0x1e, 1, 0, 0, 0, 0],
        ] {
            let fixture = fixture(
                vec![ty(12, &[1], &["id"]), ty(4, &[], &[])],
                vec![(1, Kind::Data, encoded)],
                1,
                CompressionKind::None,
                Some(vec![
                    proto::ColumnEncoding {
                        kind: Some(0),
                        ..Default::default()
                    },
                    proto::ColumnEncoding {
                        kind: Some(2),
                        ..Default::default()
                    },
                ]),
            );
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                fixture.reader(ReaderLimits::default()).next().unwrap()
            }));
            assert!(result.is_ok());
            assert!(result.unwrap().is_err());
        }
    }
    #[test]
    fn malicious_schema_references_and_timezone_fail_at_checked_handoff() {
        for mutate in 0..4 {
            let mut fixture = integers(CompressionKind::None);
            match mutate {
                0 => fixture.footer.types[0].subtypes[0] = 0,
                1 => fixture.footer.types[0].subtypes[0] = 99,
                2 => fixture.stripe.writer_timezone = Some("invalid zone".into()),
                _ => fixture.stripe.streams[0].length = Some(u64::MAX),
            }
            assert!(
                CheckedMetadata::try_new(
                    fixture.bytes.len() as u64,
                    fixture.ps,
                    fixture.footer,
                    vec![fixture.stripe],
                    &ReaderLimits::default()
                )
                .is_err()
            );
        }
    }

    #[test]
    fn remaining_primitive_binary_date_and_sparse_union_types_decode_real_values() {
        use arrow::array::{
            BinaryArray, BooleanArray, Date32Array, Float32Array, Float64Array, Int8Array,
            Int16Array, Int32Array, UnionArray,
        };
        let types = vec![
            ty(
                12,
                &[1, 2, 3, 4, 5, 6, 7, 8, 9],
                &[
                    "bool", "byte", "short", "int", "float", "double", "binary", "date", "union",
                ],
            ),
            ty(0, &[], &[]),
            ty(1, &[], &[]),
            ty(2, &[], &[]),
            ty(3, &[], &[]),
            ty(5, &[], &[]),
            ty(6, &[], &[]),
            ty(8, &[], &[]),
            ty(15, &[], &[]),
            ty(13, &[10, 11], &[]),
            ty(4, &[], &[]),
            ty(7, &[], &[]),
        ];
        let f32s = [1.5f32, -2.5]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        let f64s = [3.25f64, -4.75]
            .into_iter()
            .flat_map(f64::to_le_bytes)
            .collect();
        let fixture = fixture(
            types,
            vec![
                (1, Kind::Data, vec![255, 0b1000_0000]),
                (2, Kind::Data, vec![254, 250, 7]),
                (3, Kind::Data, signed(&[123, -22])),
                (4, Kind::Data, signed(&[12345, -12345])),
                (5, Kind::Data, f32s),
                (6, Kind::Data, f64s),
                (7, Kind::Length, unsigned(&[2, 0])),
                (7, Kind::Data, vec![0, 255]),
                (8, Kind::Data, signed(&[0, -1])),
                (9, Kind::Data, vec![254, 0, 1]),
                (10, Kind::Data, signed(&[8])),
                (11, Kind::Length, unsigned(&[1])),
                (11, Kind::Data, b"u".to_vec()),
            ],
            2,
            CompressionKind::None,
            None,
        );
        let batch = fixture
            .reader(ReaderLimits::default())
            .next()
            .unwrap()
            .unwrap();
        assert!(
            batch
                .column(0)
                .as_any()
                .downcast_ref::<BooleanArray>()
                .unwrap()
                .value(0)
        );
        assert!(
            !batch
                .column(0)
                .as_any()
                .downcast_ref::<BooleanArray>()
                .unwrap()
                .value(1)
        );
        assert_eq!(
            batch
                .column(1)
                .as_any()
                .downcast_ref::<Int8Array>()
                .unwrap()
                .values(),
            &[-6, 7]
        );
        assert_eq!(
            batch
                .column(2)
                .as_any()
                .downcast_ref::<Int16Array>()
                .unwrap()
                .values(),
            &[123, -22]
        );
        assert_eq!(
            batch
                .column(3)
                .as_any()
                .downcast_ref::<Int32Array>()
                .unwrap()
                .values(),
            &[12345, -12345]
        );
        assert_eq!(
            batch
                .column(4)
                .as_any()
                .downcast_ref::<Float32Array>()
                .unwrap()
                .values(),
            &[1.5, -2.5]
        );
        assert_eq!(
            batch
                .column(5)
                .as_any()
                .downcast_ref::<Float64Array>()
                .unwrap()
                .values(),
            &[3.25, -4.75]
        );
        assert_eq!(
            batch
                .column(6)
                .as_any()
                .downcast_ref::<BinaryArray>()
                .unwrap()
                .value(0),
            &[0, 255]
        );
        assert_eq!(
            batch
                .column(7)
                .as_any()
                .downcast_ref::<Date32Array>()
                .unwrap()
                .values(),
            &[0, -1]
        );
        let union = batch
            .column(8)
            .as_any()
            .downcast_ref::<UnionArray>()
            .unwrap();
        assert_eq!(union.type_id(0), 0);
        assert_eq!(union.type_id(1), 1);
        assert_eq!(
            union
                .child(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            8
        );
        assert_eq!(
            union
                .child(1)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap()
                .value(1),
            "u"
        );
    }

    #[test]
    fn decimal_scale_timestamp_overflow_union_tags_and_native_integer_widths_fail() {
        let mut decimal = ty(14, &[], &[]);
        decimal.precision = Some(10);
        decimal.scale = Some(2);
        let cases = vec![
            fixture(
                vec![ty(12, &[1], &["decimal"]), decimal],
                vec![
                    (1, Kind::Data, vec![2]),
                    (1, Kind::Secondary, signed(&[i32::MAX as i64])),
                ],
                1,
                CompressionKind::None,
                None,
            ),
            fixture(
                vec![ty(12, &[1], &["timestamp"]), ty(9, &[], &[])],
                vec![
                    (1, Kind::Data, signed(&[i64::MAX])),
                    (1, Kind::Secondary, unsigned(&[0])),
                ],
                1,
                CompressionKind::None,
                None,
            ),
            fixture(
                vec![ty(12, &[1], &["union"]), ty(13, &[2], &[]), ty(4, &[], &[])],
                vec![(1, Kind::Data, vec![255, 8]), (2, Kind::Data, signed(&[1]))],
                1,
                CompressionKind::None,
                None,
            ),
            fixture(
                vec![ty(12, &[1], &["short"]), ty(2, &[], &[])],
                vec![(1, Kind::Data, vec![0x7e, 0, 0, 0, 0, 0, 0, 0, 0, 0])],
                1,
                CompressionKind::None,
                Some(vec![
                    proto::ColumnEncoding {
                        kind: Some(0),
                        ..Default::default()
                    },
                    proto::ColumnEncoding {
                        kind: Some(2),
                        ..Default::default()
                    },
                ]),
            ),
        ];
        for fixture in cases {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                fixture.reader(ReaderLimits::default()).next().unwrap()
            }));
            assert!(result.is_ok());
            assert!(result.unwrap().is_err());
        }
    }

    #[test]
    fn unknown_raw_proto_enums_are_rejected_before_default_getters_can_normalize_them() {
        for mutation in 0..4 {
            let mut fixture = integers(CompressionKind::None);
            match mutation {
                0 => fixture.ps.compression = Some(99),
                1 => fixture.footer.types[1].kind = Some(99),
                2 => fixture.stripe.streams[0].kind = Some(99),
                _ => fixture.stripe.columns[1].kind = Some(99),
            }
            assert!(
                CheckedMetadata::try_new(
                    fixture.bytes.len() as u64,
                    fixture.ps,
                    fixture.footer,
                    vec![fixture.stripe],
                    &ReaderLimits::default()
                )
                .is_err()
            );
        }
    }

    #[test]
    fn bounded_rle_corpus_never_panics_or_publishes_more_than_declared_rows() {
        let mut state = 0x4f52435f50415253u64;
        for kind in [2, 3, 4] {
            for _ in 0..512 {
                let mut encoded = vec![0; 48];
                for byte in &mut encoded {
                    state = state
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    *byte = (state >> 32) as u8;
                }
                let fixture = fixture(
                    vec![ty(12, &[1], &["value"]), ty(kind, &[], &[])],
                    vec![(1, Kind::Data, encoded)],
                    32,
                    CompressionKind::None,
                    Some(vec![
                        proto::ColumnEncoding {
                            kind: Some(0),
                            ..Default::default()
                        },
                        proto::ColumnEncoding {
                            kind: Some(2),
                            ..Default::default()
                        },
                    ]),
                );
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let mut reader = fixture.reader(ReaderLimits {
                        batch_rows: 16,
                        ..Default::default()
                    });
                    let mut rows = 0;
                    for batch in reader.by_ref() {
                        match batch {
                            Ok(batch) => rows += batch.num_rows(),
                            Err(_) => break,
                        }
                    }
                    assert!(rows <= 32);
                    // A stream may finish successfully or terminate at the first
                    // error. Neither outcome may resume decoding afterward.
                    assert!(reader.next().is_none());
                }));
                assert!(result.is_ok(), "kind{kind} corpusseed{state}");
            }
        }
    }

    #[test]
    fn metadata_schema_and_capacity_account_require_no_source_reader() {
        let fixture = integers(CompressionKind::None);
        let limits = ReaderLimits::default();
        let metadata = fixture.checked(&limits);
        assert_eq!(metadata.schema().unwrap().field(0).name(), "id");
        assert_eq!(metadata.total_row_count(), 4);
        assert!(metadata.retained_bytes() > metadata.metadata_encoded_bytes() as u64);
        assert!(
            limits.working_bytes_upper_bound().unwrap()
                > limits.max_decoded_stripe_bytes + 2 * limits.max_batch_bytes
        );
    }

    #[test]
    fn captured_tiny_scalar_files_tighten_safely_below_a64_mib_finite_pool() {
        let mut fixtures = vec![strings(&[1, 2], b"abb"), dictionary()];
        fixtures.extend(
            [
                CompressionKind::None,
                CompressionKind::Zlib,
                CompressionKind::Snappy,
                CompressionKind::Lz4,
                CompressionKind::Zstd,
            ]
            .into_iter()
            .map(integers),
        );
        for fixture in fixtures {
            let base = ReaderLimits::default();
            let metadata = fixture.checked(&base);
            let limits = metadata.reader_limits(&base).unwrap();
            assert!(limits.working_bytes_upper_bound().unwrap() < 64 * 1024 * 1024);
            let mut reader = BoundedArrowReader::try_new(
                fixture.bytes.clone(),
                metadata,
                limits,
                Arc::new(|| Ok(())),
            )
            .unwrap();
            let mut rows = 0;
            for batch in reader.by_ref() {
                rows += batch.unwrap().num_rows();
            }
            assert_eq!(rows, fixture.footer.number_of_rows() as usize);
        }
    }

    #[test]
    fn ancient_dates_require_explicit_proleptic_calendar_and_modern_hybrid_dates_work() {
        use arrow::array::Date32Array;
        for calendar in [None, Some(1), Some(2)] {
            let mut fixture = fixture(
                vec![ty(12, &[1], &["date"]), ty(15, &[], &[])],
                vec![(1, Kind::Data, signed(&[-150_000]))],
                1,
                CompressionKind::None,
                None,
            );
            fixture.footer.calendar = calendar;
            let fixture = fixture.rewrap_metadata();
            let result = fixture.reader(ReaderLimits::default()).next().unwrap();
            if calendar == Some(2) {
                assert_eq!(
                    result
                        .unwrap()
                        .column(0)
                        .as_any()
                        .downcast_ref::<Date32Array>()
                        .unwrap()
                        .value(0),
                    -150_000
                );
            } else {
                assert!(result.unwrap_err().to_string().contains("calendar"));
            }
        }
        let mut fixture = fixture(
            vec![ty(12, &[1], &["date"]), ty(15, &[], &[])],
            vec![(1, Kind::Data, signed(&[-141_427, 0]))],
            2,
            CompressionKind::None,
            None,
        );
        fixture.footer.calendar = Some(1);
        assert!(
            fixture
                .rewrap_metadata()
                .reader(ReaderLimits::default())
                .next()
                .unwrap()
                .is_ok()
        );
    }

    #[test]
    fn modern_non_utc_timestamp_preserves_wall_time_and_instant_remains_utc() {
        for timezone in ["America/New_York", "Asia/Shanghai"] {
            let mut fixture = fixture(
                vec![
                    ty(12, &[1, 2], &["wall_time", "instant"]),
                    ty(9, &[], &[]),
                    ty(18, &[], &[]),
                ],
                vec![
                    (1, Kind::Data, signed(&[0])),
                    (1, Kind::Secondary, unsigned(&[0])),
                    (2, Kind::Data, signed(&[0])),
                    (2, Kind::Secondary, unsigned(&[0])),
                ],
                1,
                CompressionKind::None,
                None,
            );
            fixture.stripe.writer_timezone = Some(timezone.into());
            let fixture = fixture.rewrap_metadata();
            let batch = fixture
                .reader(ReaderLimits::default())
                .next()
                .unwrap()
                .unwrap();
            for index in [0, 1] {
                assert_eq!(
                    batch
                        .column(index)
                        .as_any()
                        .downcast_ref::<TimestampNanosecondArray>()
                        .unwrap()
                        .value(0),
                    1_420_070_400_000_000_000
                );
            }
            assert_eq!(
                batch.schema().field(0).data_type(),
                &arrow::datatypes::DataType::Timestamp(
                    arrow::datatypes::TimeUnit::Nanosecond,
                    None
                )
            );
            assert_eq!(
                batch.schema().field(1).data_type(),
                &arrow::datatypes::DataType::Timestamp(
                    arrow::datatypes::TimeUnit::Nanosecond,
                    Some("UTC".into())
                )
            );
        }
    }

    #[test]
    fn missing_or_unknown_wall_timestamp_timezone_fails_row_binding_without_utc_fallback() {
        for timezone in [None, Some("not-a-timezone")] {
            let mut fixture = fixture(
                vec![ty(12, &[1], &["timestamp"]), ty(9, &[], &[])],
                vec![
                    (1, Kind::Data, signed(&[0])),
                    (1, Kind::Secondary, unsigned(&[0])),
                ],
                1,
                CompressionKind::None,
                None,
            );
            fixture.stripe.writer_timezone = timezone.map(str::to_owned);
            let fixture = fixture.rewrap_metadata();
            let failure = CheckedMetadata::try_new(
                fixture.bytes.len() as u64,
                fixture.ps,
                fixture.footer,
                vec![fixture.stripe],
                &ReaderLimits::default(),
            )
            .unwrap_err();
            assert!(failure.to_string().contains("writer timezone"));
        }
        let mut fixture = fixture(
            vec![ty(12, &[1], &["instant"]), ty(18, &[], &[])],
            vec![
                (1, Kind::Data, signed(&[0])),
                (1, Kind::Secondary, unsigned(&[0])),
            ],
            1,
            CompressionKind::None,
            None,
        );
        fixture.stripe.writer_timezone = None;
        assert!(
            fixture
                .rewrap_metadata()
                .reader(ReaderLimits::default())
                .next()
                .unwrap()
                .is_ok()
        );
    }

    #[test]
    fn decimal_signed_value_scales_are_exact_and_declared_precision_is_enforced() {
        for (value, scale, precision, expected) in [
            (12_i128, -1_i64, 10, Some(12_000_i128)),
            (123_450, 3, 10, Some(12_345)),
            (123_451, 3, 10, None),
            (12345, 2, 2, None),
        ] {
            let mut decimal = ty(14, &[], &[]);
            decimal.precision = Some(precision);
            decimal.scale = Some(2);
            let mut data = Vec::new();
            varint(((value << 1) ^ (value >> 127)) as u128, &mut data);
            let fixture = fixture(
                vec![ty(12, &[1], &["decimal"]), decimal],
                vec![
                    (1, Kind::Data, data),
                    (1, Kind::Secondary, signed(&[scale])),
                ],
                1,
                CompressionKind::None,
                None,
            );
            let result = fixture.reader(ReaderLimits::default()).next().unwrap();
            if let Some(expected) = expected {
                assert_eq!(
                    result
                        .unwrap()
                        .column(0)
                        .as_any()
                        .downcast_ref::<Decimal128Array>()
                        .unwrap()
                        .value(0),
                    expected
                );
            } else {
                assert!(result.is_err());
            }
        }
    }

    #[test]
    fn full_width_signed_deltas_and_narrow_patched_base_values_preserve_extremes() {
        use arrow::array::Int16Array;
        let encodings = || {
            Some(vec![
                proto::ColumnEncoding {
                    kind: Some(0),
                    ..Default::default()
                },
                proto::ColumnEncoding {
                    kind: Some(2),
                    ..Default::default()
                },
            ])
        };
        let mut fixed = vec![0xc0, 1, 0];
        varint(u64::MAX.into(), &mut fixed);
        let fixture = fixture(
            vec![ty(12, &[1], &["long"]), ty(4, &[], &[])],
            vec![(1, Kind::Data, fixed)],
            2,
            CompressionKind::None,
            encodings(),
        );
        assert_eq!(
            fixture
                .reader(ReaderLimits::default())
                .next()
                .unwrap()
                .unwrap()
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .values(),
            &[0, i64::MIN]
        );
        let mut varying = vec![0xfe, 2];
        varint(u64::MAX.into(), &mut varying);
        varying.push(2);
        varying.extend_from_slice(&(1u64 << 63).to_be_bytes());
        let fixture = self::fixture(
            vec![ty(12, &[1], &["long"]), ty(4, &[], &[])],
            vec![(1, Kind::Data, varying)],
            3,
            CompressionKind::None,
            encodings(),
        );
        assert_eq!(
            fixture
                .reader(ReaderLimits::default())
                .next()
                .unwrap()
                .unwrap()
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .values(),
            &[i64::MIN, i64::MIN + 1, 1]
        );
        let fixture = self::fixture(
            vec![ty(12, &[1], &["short"]), ty(2, &[], &[])],
            vec![(
                1,
                Kind::Data,
                vec![0x80, 2, 0x4e, 0x21, 0x80, 0x80, 0, 0x60, 0xbf, 0xff, 0x80],
            )],
            3,
            CompressionKind::None,
            encodings(),
        );
        assert_eq!(
            fixture
                .reader(ReaderLimits::default())
                .next()
                .unwrap()
                .unwrap()
                .column(0)
                .as_any()
                .downcast_ref::<Int16Array>()
                .unwrap()
                .values(),
            &[i16::MIN, i16::MIN + 1, i16::MAX]
        );
        let fixture = self::fixture(
            vec![ty(12, &[1], &["long"]), ty(4, &[], &[])],
            vec![(1, Kind::Data, vec![0x80, 2, 0, 0, 0, 0x60])],
            3,
            CompressionKind::None,
            encodings(),
        );
        assert_eq!(
            fixture
                .reader(ReaderLimits::default())
                .next()
                .unwrap()
                .unwrap()
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .values(),
            &[0, 1, 1]
        );
    }

    #[test]
    fn checked_tail_geometry_requires_actual_framing_without_reserializing_postscript() {
        let fixture = integers(CompressionKind::None);
        let limits = ReaderLimits::default();
        let tail = fixture.footer.content_length.unwrap();
        let raw_ps_length = *fixture.bytes.last().unwrap() as u64;
        for mutation in 0..4 {
            let mut ps = fixture.ps.clone();
            match mutation {
                0 => ps.footer_length = Some(u64::MAX),
                1 => ps.metadata_length = Some(u64::MAX),
                2 => ps.magic = Some("bad".into()),
                _ => ps.footer_length = Some(0),
            }
            assert!(
                CheckedMetadata::try_new_with_tail(
                    fixture.bytes.len() as u64,
                    tail,
                    raw_ps_length,
                    ps,
                    fixture.footer.clone(),
                    vec![fixture.stripe.clone()],
                    &limits
                )
                .is_err()
            );
        }
        // An unknown field lengthens the real PostScript but is absent from
        // its materialized message. Captured framing, not encoded_len, wins.
        let mut bytes = fixture.bytes[..fixture.bytes.len() - 1].to_vec();
        bytes.extend([0xf8, 1, 1]);
        bytes.push(raw_ps_length as u8 + 3);
        let metadata = CheckedMetadata::try_new_with_tail(
            bytes.len() as u64,
            tail,
            raw_ps_length + 3,
            fixture.ps.clone(),
            fixture.footer.clone(),
            vec![fixture.stripe.clone()],
            &limits,
        )
        .unwrap();
        assert_eq!(metadata.total_row_count(), 4);
        let mut footer = fixture.footer.clone();
        footer.content_length = None;
        let footer_bytes = footer.encode_to_vec();
        let mut ps = fixture.ps.clone();
        ps.footer_length = Some(footer_bytes.len() as u64);
        let ps_bytes = ps.encode_to_vec();
        let mut bytes = fixture.bytes[..tail as usize].to_vec();
        bytes.extend(footer_bytes);
        bytes.extend_from_slice(&ps_bytes);
        bytes.push(ps_bytes.len() as u8);
        assert!(
            CheckedMetadata::try_new(
                bytes.len() as u64,
                ps.clone(),
                footer.clone(),
                vec![fixture.stripe.clone()],
                &limits
            )
            .is_err()
        );
        let checked = CheckedMetadata::try_new_with_tail(
            bytes.len() as u64,
            tail,
            ps_bytes.len() as u64,
            ps,
            footer,
            vec![fixture.stripe],
            &limits,
        )
        .unwrap();
        let mut reader = BoundedArrowReader::try_new(
            Bytes::from(bytes),
            Arc::new(checked),
            limits,
            Arc::new(|| Ok(())),
        )
        .unwrap();
        assert_eq!(reader.next().unwrap().unwrap().num_rows(), 4);
    }

    #[test]
    fn empty_structs_preserve_declared_rows_including_nullable_nested_slots() {
        for present in [None, Some(vec![255, 0b1010_0000])] {
            let streams = present
                .into_iter()
                .map(|bytes| (1, Kind::Present, bytes))
                .collect();
            let fixture = fixture(
                vec![ty(12, &[1], &["empty"]), ty(12, &[], &[])],
                streams,
                3,
                CompressionKind::None,
                None,
            );
            let batch = fixture
                .reader(ReaderLimits::default())
                .next()
                .unwrap()
                .unwrap();
            assert_eq!(batch.num_rows(), 3);
            assert_eq!(batch.column(0).len(), 3);
        }
    }
}
