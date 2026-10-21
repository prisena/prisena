//! Self-contained security regressions for the selected synchronous OCF reader.

#[cfg(test)]
mod tests {
    use arrow_array::Int64Array;
    use arrow_avro::compression::CompressionCodec;
    use arrow_avro::reader::ReaderBuilder;
    use arrow_avro::writer::WriterBuilder;
    use arrow_schema::{DataType, Field, Schema};
    use std::io::{self, BufRead, Cursor, Read};
    use std::sync::Arc;

    const SYNC: [u8; 16] = *b"0123456789abcdef";
    const LONG_SCHEMA: &str =
        r#"{"type":"record","name":"R","fields":[{"name":"v","type":"long"}]}"#;

    fn long(mut n: i64, out: &mut Vec<u8>) {
        n = (n << 1) ^ (n >> 63);
        let mut n = n as u64;
        while n >= 128 {
            out.push(n as u8 | 128);
            n >>= 7;
        }
        out.push(n as u8);
    }

    fn bytes(value: &[u8], out: &mut Vec<u8>) {
        long(value.len() as i64, out);
        out.extend(value);
    }

    fn header(schema: &str, codec: &str) -> Vec<u8> {
        let mut out = b"Obj\x01".to_vec();
        long(2, &mut out);
        bytes(b"avro.schema", &mut out);
        bytes(schema.as_bytes(), &mut out);
        bytes(b"avro.codec", &mut out);
        bytes(codec.as_bytes(), &mut out);
        long(0, &mut out);
        out.extend(SYNC);
        out
    }

    fn ocf(schema: &str, codec: &str, count: i64, payload: &[u8]) -> Vec<u8> {
        let mut out = header(schema, codec);
        long(count, &mut out);
        long(payload.len() as i64, &mut out);
        out.extend(payload);
        out.extend(SYNC);
        out
    }

    struct Fragments {
        bytes: Cursor<Vec<u8>>,
        splits: Vec<usize>,
    }
    impl Read for Fragments {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let input = self.fill_buf()?;
            let n = out.len().min(input.len());
            out[..n].copy_from_slice(&input[..n]);
            self.consume(n);
            Ok(n)
        }
    }
    impl BufRead for Fragments {
        fn fill_buf(&mut self) -> io::Result<&[u8]> {
            let at = self.bytes.position() as usize;
            let end = self
                .splits
                .iter()
                .copied()
                .find(|&n| n > at)
                .unwrap_or(self.bytes.get_ref().len());
            Ok(&self.bytes.get_ref()[at..end])
        }
        fn consume(&mut self, n: usize) {
            self.bytes.set_position(self.bytes.position() + n as u64);
        }
    }

    fn rows(
        input: impl BufRead,
        builder: ReaderBuilder,
    ) -> Result<usize, arrow_schema::ArrowError> {
        builder
            .build(input)?
            .try_fold(0, |sum, batch| batch.map(|b| sum + b.num_rows()))
    }

    #[test]
    fn all_header_and_block_sync_splits_preserve_the_full_marker() {
        let bytes = ocf(LONG_SCHEMA, "null", 3, &[2, 4, 6]);
        let h = header(LONG_SCHEMA, "null").len();
        for split in 1..16 {
            let input = Fragments {
                bytes: Cursor::new(bytes.clone()),
                splits: vec![h - 16 + split, bytes.len() - 16 + split],
            };
            assert_eq!(
                rows(input, ReaderBuilder::new()).unwrap(),
                3,
                "split {split}"
            );
        }
    }

    #[test]
    fn corrupted_sync_is_checked_before_snappy_decode_at_all_splits() {
        for split in 1..16 {
            let mut bytes = ocf(LONG_SCHEMA, "snappy", 3, &[0]);
            let marker = bytes.len() - 16;
            bytes[marker + split] ^= 0x80;
            let input = Fragments {
                bytes: Cursor::new(bytes),
                splits: vec![marker + split],
            };
            let mut reader = ReaderBuilder::new().build(input).unwrap();
            assert!(
                reader
                    .next()
                    .unwrap()
                    .unwrap_err()
                    .to_string()
                    .contains("sync marker")
            );
            assert!(reader.next().is_none());
            assert!(reader.next().is_none());
        }
    }

    #[test]
    fn short_snappy_and_bad_crc_return_one_error_then_end() {
        for size in 0..4 {
            let mut reader = ReaderBuilder::new()
                .build(Cursor::new(ocf(LONG_SCHEMA, "snappy", 1, &vec![0; size])))
                .unwrap();
            assert!(
                reader
                    .next()
                    .unwrap()
                    .unwrap_err()
                    .to_string()
                    .contains("four-byte checksum")
            );
            assert!(reader.next().is_none());
        }
        // Raw Snappy: advertised decoded length 1, one literal byte, incorrect CRC.
        let mut reader = ReaderBuilder::new()
            .build(Cursor::new(ocf(
                LONG_SCHEMA,
                "snappy",
                1,
                &[1, 0, 2, 0, 0, 0, 0],
            )))
            .unwrap();
        assert!(
            reader
                .next()
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("CRC mismatch")
        );
        assert!(reader.next().is_none());
    }

    #[test]
    fn first_error_is_returned_once_without_further_source_polling() {
        use std::cell::Cell;
        use std::rc::Rc;
        struct Counted {
            input: Cursor<Vec<u8>>,
            polls: Rc<Cell<usize>>,
        }
        impl Read for Counted {
            fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
                self.input.read(out)
            }
        }
        impl BufRead for Counted {
            fn fill_buf(&mut self) -> io::Result<&[u8]> {
                self.polls.set(self.polls.get() + 1);
                self.input.fill_buf()
            }
            fn consume(&mut self, n: usize) {
                self.input.consume(n);
            }
        }
        let polls = Rc::new(Cell::new(0));
        let mut input = ocf(LONG_SCHEMA, "null", 1, &[2]);
        *input.last_mut().unwrap() ^= 1;
        let input = Counted {
            input: Cursor::new(input),
            polls: polls.clone(),
        };
        let mut reader = ReaderBuilder::new().build(input).unwrap();
        assert!(reader.next().unwrap().is_err());
        let after_error = polls.get();
        assert!(reader.next().is_none());
        assert!(reader.next().is_none());
        assert_eq!(polls.get(), after_error);
    }

    #[test]
    fn stored_length_is_rejected_before_reading_payload() {
        let mut input = header(LONG_SCHEMA, "null");
        long(1, &mut input);
        long(i64::MAX, &mut input);
        let mut reader = ReaderBuilder::new()
            .with_block_limits(1, 1)
            .build(Cursor::new(input))
            .unwrap();
        assert!(
            reader
                .next()
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("stored block")
        );
        assert!(reader.next().is_none());
    }

    #[test]
    fn null_rows_use_record_count_and_are_bounded_before_payload() {
        let schema = r#"{"type":"record","name":"R","fields":[{"name":"n","type":"null"}]}"#;
        let bytes = ocf(schema, "null", 3, &[]);
        assert_eq!(
            rows(
                Cursor::new(bytes.clone()),
                ReaderBuilder::new().with_decode_limits(3, 0, 0)
            )
            .unwrap(),
            3
        );
        let mut reader = ReaderBuilder::new()
            .with_decode_limits(2, 0, 0)
            .build(Cursor::new(bytes))
            .unwrap();
        assert!(
            reader
                .next()
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("record count")
        );
        assert!(reader.next().is_none());
        let bytes = ocf(schema, "null", i64::MAX, &[]);
        assert!(
            rows(Cursor::new(bytes), ReaderBuilder::new())
                .unwrap_err()
                .to_string()
                .contains("record count")
        );
    }

    #[test]
    fn collection_budget_is_cumulative_nested_and_checked_before_null_iteration() {
        let schema = r#"{"type":"record","name":"R","fields":[{"name":"n","type":{"type":"array","items":"null"}}]}"#;
        assert_eq!(
            rows(
                Cursor::new(ocf(schema, "null", 1, &[6, 0])),
                ReaderBuilder::new().with_decode_limits(1, 3, 16)
            )
            .unwrap(),
            1
        );
        assert!(
            rows(
                Cursor::new(ocf(schema, "null", 1, &[6, 0])),
                ReaderBuilder::new().with_decode_limits(1, 2, 16)
            )
            .unwrap_err()
            .to_string()
            .contains("collection item")
        );
        // Two Avro array blocks of two nulls each must share the same limit.
        assert!(
            rows(
                Cursor::new(ocf(schema, "null", 1, &[4, 4, 0])),
                ReaderBuilder::new().with_decode_limits(1, 3, 16)
            )
            .unwrap_err()
            .to_string()
            .contains("collection item")
        );
        // More than one Arrow batch must still share one OCF-block limit.
        assert!(
            rows(
                Cursor::new(ocf(schema, "null", 2, &[4, 0, 4, 0])),
                ReaderBuilder::new()
                    .with_batch_size(1)
                    .with_decode_limits(2, 3, 16)
            )
            .unwrap_err()
            .to_string()
            .contains("collection item")
        );
        let nested = r#"{"type":"record","name":"R","fields":[{"name":"n","type":{"type":"array","items":{"type":"array","items":"null"}}}]}"#;
        assert!(
            rows(
                Cursor::new(ocf(nested, "null", 1, &[2, 6, 0, 0])),
                ReaderBuilder::new().with_decode_limits(1, 3, 16)
            )
            .unwrap_err()
            .to_string()
            .contains("collection item")
        );
        // Small varint, huge zero-width collection: no allocation or iteration.
        let mut payload = vec![];
        long(1_000_001, &mut payload);
        payload.push(0);
        assert!(
            rows(
                Cursor::new(ocf(schema, "null", 1, &payload)),
                ReaderBuilder::new()
            )
            .unwrap_err()
            .to_string()
            .contains("collection item")
        );
    }

    #[test]
    fn map_and_value_bytes_have_exact_caller_bounds() {
        let map = r#"{"type":"record","name":"R","fields":[{"name":"n","type":{"type":"map","values":"null"}}]}"#;
        assert_eq!(
            rows(
                Cursor::new(ocf(map, "null", 1, &[2, 6, b'a', b'b', b'c', 0])),
                ReaderBuilder::new().with_decode_limits(1, 1, 3)
            )
            .unwrap(),
            1
        );
        assert!(
            rows(
                Cursor::new(ocf(map, "null", 1, &[2, 6, b'a', b'b', b'c', 0])),
                ReaderBuilder::new().with_decode_limits(1, 0, 3)
            )
            .unwrap_err()
            .to_string()
            .contains("collection item")
        );
        for kind in ["string", "bytes"] {
            let schema = format!(
                r#"{{"type":"record","name":"R","fields":[{{"name":"v","type":"{kind}"}}]}}"#
            );
            let input = ocf(&schema, "null", 1, &[6, b'a', b'b', b'c']);
            assert_eq!(
                rows(
                    Cursor::new(input.clone()),
                    ReaderBuilder::new().with_decode_limits(1, 0, 3)
                )
                .unwrap(),
                1
            );
            assert!(
                rows(
                    Cursor::new(input),
                    ReaderBuilder::new().with_decode_limits(1, 0, 2)
                )
                .unwrap_err()
                .to_string()
                .contains("value size")
            );
        }
        let fixed = r#"{"type":"record","name":"R","fields":[{"name":"n","type":{"type":"fixed","name":"F","size":3}}]}"#;
        assert!(
            rows(
                Cursor::new(ocf(fixed, "null", 1, b"abc")),
                ReaderBuilder::new().with_decode_limits(1, 0, 2)
            )
            .unwrap_err()
            .to_string()
            .contains("value size")
        );
    }

    #[test]
    fn nullable_fixed_padding_uses_value_and_cumulative_decoded_bounds() {
        let schema = r#"{"type":"record","name":"R","fields":[{"name":"n","type":["null",{"type":"fixed","name":"F","size":3}]}]}"#;
        // Two null tags consume two input bytes and produce six padding bytes.
        let input = ocf(schema, "null", 2, &[0, 0]);
        assert_eq!(
            rows(
                Cursor::new(input.clone()),
                ReaderBuilder::new()
                    .with_block_limits(2, 8)
                    .with_decode_limits(2, 0, 3)
            )
            .unwrap(),
            2
        );
        assert!(
            rows(
                Cursor::new(input.clone()),
                ReaderBuilder::new()
                    .with_batch_size(1)
                    .with_block_limits(2, 7)
                    .with_decode_limits(2, 0, 3)
            )
            .unwrap_err()
            .to_string()
            .contains("null padding")
        );
        assert!(
            rows(
                Cursor::new(input),
                ReaderBuilder::new().with_decode_limits(2, 0, 2)
            )
            .unwrap_err()
            .to_string()
            .contains("value size")
        );
        let huge = r#"{"type":"record","name":"R","fields":[{"name":"n","type":["null",{"type":"fixed","name":"F","size":2147483647}]}]}"#;
        assert!(
            rows(
                Cursor::new(ocf(huge, "null", 1, &[0])),
                ReaderBuilder::new()
            )
            .unwrap_err()
            .to_string()
            .contains("value size")
        );
    }

    #[test]
    fn invalid_nullable_union_indices_are_errors() {
        for branches in [r#"["null","long"]"#, r#"["long","null"]"#] {
            let schema = format!(
                r#"{{"type":"record","name":"R","fields":[{{"name":"v","type":{branches}}}]}}"#
            );
            for tag in [1, 4, 6] {
                assert!(
                    rows(
                        Cursor::new(ocf(&schema, "null", 1, &[tag, 2])),
                        ReaderBuilder::new()
                    )
                    .unwrap_err()
                    .to_string()
                    .contains("union branch index")
                );
            }
        }
    }

    #[test]
    fn truncated_blocks_and_payload_count_mismatches_are_errors() {
        let valid = ocf(LONG_SCHEMA, "null", 1, &[2]);
        for n in header(LONG_SCHEMA, "null").len() + 1..valid.len() {
            let mut reader = ReaderBuilder::new()
                .build(Cursor::new(valid[..n].to_vec()))
                .unwrap();
            assert!(reader.next().unwrap().is_err(), "length {n}");
            assert!(reader.next().is_none());
        }
        assert!(
            rows(
                Cursor::new(ocf(LONG_SCHEMA, "null", 1, &[2, 4])),
                ReaderBuilder::new()
            )
            .unwrap_err()
            .to_string()
            .contains("trailing payload")
        );
        assert!(
            rows(
                Cursor::new(ocf(LONG_SCHEMA, "null", 2, &[2])),
                ReaderBuilder::new()
            )
            .is_err()
        );
    }

    #[test]
    fn every_codec_has_exact_and_one_smaller_stored_and_decoded_bounds() {
        let schema = Schema::new(vec![Field::new("v", DataType::Int64, false)]);
        let batch = arrow_array::RecordBatch::try_new(
            Arc::new(schema.clone()),
            vec![Arc::new(Int64Array::from(vec![1, 2, 3]))],
        )
        .unwrap();
        for codec in [
            None,
            Some(CompressionCodec::Deflate),
            Some(CompressionCodec::Snappy),
            Some(CompressionCodec::ZStandard),
            Some(CompressionCodec::Bzip2),
            Some(CompressionCodec::Xz),
        ] {
            let mut writer = WriterBuilder::new(schema.clone())
                .with_compression(codec)
                .build::<_, arrow_avro::writer::format::AvroOcfFormat>(Vec::new())
                .unwrap();
            writer.write(&batch).unwrap();
            writer.finish().unwrap();
            let input = writer.into_inner();
            let h = ReaderBuilder::new()
                .build(Cursor::new(input.clone()))
                .unwrap()
                .avro_header()
                .clone();
            // HeaderDecoder stops exactly at the marker; parse block framing with a tiny varint helper.
            let mut at = input.windows(16).position(|w| w == h.sync()).unwrap() + 16;
            fn value(input: &[u8], at: &mut usize) -> usize {
                let mut result = 0;
                let mut shift = 0;
                loop {
                    let b = input[*at];
                    *at += 1;
                    result |= ((b & 127) as usize) << shift;
                    if b < 128 {
                        return result >> 1;
                    }
                    shift += 7;
                }
            }
            assert_eq!(value(&input, &mut at), 3);
            let stored = value(&input, &mut at);
            let exact = ReaderBuilder::new().with_block_limits(stored, 3);
            let mut reader = exact.build(Cursor::new(input.clone())).unwrap();
            let out = reader.next().unwrap().unwrap();
            assert_eq!(out.num_rows(), 3, "{codec:?}");
            assert_eq!(
                out.column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap()
                    .values()
                    .as_ref(),
                &[1, 2, 3]
            );
            assert!(reader.next().is_none());
            for (stored_limit, decoded_limit, message) in [
                (stored - 1, 3, "stored block"),
                (stored, 2, "decompressed block"),
            ] {
                let mut reader = ReaderBuilder::new()
                    .with_block_limits(stored_limit, decoded_limit)
                    .build(Cursor::new(input.clone()))
                    .unwrap();
                assert!(
                    reader
                        .next()
                        .unwrap()
                        .unwrap_err()
                        .to_string()
                        .contains(message),
                    "{codec:?}"
                );
                assert!(reader.next().is_none());
            }
        }
    }
    #[test]
    fn decoded_value_work_counts_nested_zero_width_fields_and_null_expansion() {
        let schema = r#"{"type":"record","name":"R","fields":[{"name":"a","type":{"type":"array","items":{"type":"record","name":"N","fields":[{"name":"a","type":"null"},{"name":"b","type":"null"},{"name":"c","type":"null"},{"name":"d","type":"null"}]}}}]}"#;
        // Root + array + two (record + four null fields) = twelve values.
        let input = ocf(schema, "null", 1, &[4, 0]);
        assert_eq!(
            rows(
                Cursor::new(input.clone()),
                ReaderBuilder::new().with_decode_work_limit(12)
            )
            .unwrap(),
            1
        );
        assert!(
            rows(
                Cursor::new(input),
                ReaderBuilder::new().with_decode_work_limit(11)
            )
            .unwrap_err()
            .to_string()
            .contains("decoded value work")
        );
        let nullable = r#"{"type":"record","name":"R","fields":[{"name":"a","type":["null",{"type":"record","name":"N","fields":[{"name":"a","type":"long"},{"name":"b","type":"long"},{"name":"c","type":"long"},{"name":"d","type":"long"}]}]}]}"#;
        assert!(
            rows(
                Cursor::new(ocf(nullable, "null", 1, &[0])),
                ReaderBuilder::new().with_decode_work_limit(3)
            )
            .unwrap_err()
            .to_string()
            .contains("decoded value work")
        );
        // Two tiny count bytes must not trigger a million wide-record expansions.
        let mut payload = vec![];
        long(1_000_000, &mut payload);
        payload.push(0);
        assert!(
            rows(
                Cursor::new(ocf(schema, "null", 1, &payload)),
                ReaderBuilder::new().with_decode_work_limit(16)
            )
            .unwrap_err()
            .to_string()
            .contains("decoded value work")
        );
    }

    #[test]
    fn decode_checkpoint_interrupts_zero_width_work_in_small_quanta() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let check = calls.clone();
        let schema = r#"{"type":"record","name":"R","fields":[{"name":"a","type":{"type":"array","items":"null"}}]}"#;
        let mut payload = vec![];
        long(100_000, &mut payload);
        payload.push(0);
        let mut reader = ReaderBuilder::new()
            .with_decode_checkpoint(move || {
                if check.fetch_add(1, Ordering::SeqCst) >= 2 {
                    Err("cancel requested".into())
                } else {
                    Ok(())
                }
            })
            .build(Cursor::new(ocf(schema, "null", 1, &payload)))
            .unwrap();
        assert!(
            reader
                .next()
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("cancel requested")
        );
        assert!(reader.next().is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn projection_does_not_bypass_nullable_tag_validation() {
        let schema = r#"{"type":"record","name":"R","fields":[{"name":"a","type":"long"},{"name":"b","type":["null","long"]}]}"#;
        assert!(
            rows(
                Cursor::new(ocf(schema, "null", 1, &[2, 4, 2])),
                ReaderBuilder::new().with_projection(vec![0])
            )
            .unwrap_err()
            .to_string()
            .contains("union branch index")
        );
    }

    #[test]
    fn negative_collection_blocks_require_exact_byte_extents() {
        let schema = r#"{"type":"record","name":"R","fields":[{"name":"a","type":{"type":"array","items":"long"}}]}"#;
        assert_eq!(
            rows(
                Cursor::new(ocf(schema, "null", 1, &[1, 2, 84, 0])),
                ReaderBuilder::new()
            )
            .unwrap(),
            1
        );
        for size in [0, 4] {
            assert!(
                rows(
                    Cursor::new(ocf(schema, "null", 1, &[1, size, 84, 0])),
                    ReaderBuilder::new()
                )
                .unwrap_err()
                .to_string()
                .contains("declared byte size")
            );
        }
    }

    #[test]
    fn zstd_window_limit_is_independent_of_small_decoded_output() {
        // Valid raw Zstd frame, unknown content size, explicit frame window.
        for (window, valid) in [(104, true), (105, false), (160, false)] {
            let input = [0x28, 0xb5, 0x2f, 0xfd, 0, window, 25, 0, 0, 2, 4, 6];
            let result = rows(
                Cursor::new(ocf(LONG_SCHEMA, "zstandard", 3, &input)),
                ReaderBuilder::new().with_block_limits(input.len(), 3),
            );
            assert_eq!(
                result.is_ok(),
                valid,
                "window descriptor {window}: {result:?}"
            );
        }
    }

    #[test]
    fn xz_dictionary_memory_is_bounded_before_output_allocation() {
        use std::io::Write;
        let mut encoder = xz::write::XzEncoder::new(Vec::new(), 6);
        encoder.write_all(&[2, 4, 6]).unwrap();
        let stored = encoder.finish().unwrap();
        assert_eq!(
            rows(
                Cursor::new(ocf(LONG_SCHEMA, "xz", 3, &stored)),
                ReaderBuilder::new().with_block_limits(stored.len(), 3)
            )
            .unwrap(),
            3
        );
        // Keep the XZ block header valid while advertising a 128 MiB LZMA2
        // dictionary. liblzma must reject it against the 64 MiB memory ceiling.
        let mut hostile = stored;
        let start = 12;
        let header_size = (usize::from(hostile[start]) + 1) * 4;
        assert_eq!(&hostile[start + 2..start + 4], &[0x21, 1]);
        hostile[start + 4] = 30;
        let checksum_at = start + header_size - 4;
        let checksum =
            crc::Crc::<u32>::new(&crc::CRC_32_ISO_HDLC).checksum(&hostile[start..checksum_at]);
        hostile[checksum_at..checksum_at + 4].copy_from_slice(&checksum.to_le_bytes());
        let result = rows(
            Cursor::new(ocf(LONG_SCHEMA, "xz", 3, &hostile)),
            ReaderBuilder::new().with_block_limits(hostile.len(), 3),
        );
        assert!(
            result
                .unwrap_err()
                .to_string()
                .to_lowercase()
                .contains("memory")
        );
    }
    #[test]
    fn accounted_batch_bytes_span_blocks_and_reset_only_after_flush() {
        let schema = r#"{"type":"record","name":"R","fields":[{"name":"s","type":"string"}]}"#;
        let mut input = ocf(schema, "null", 1, &[6, b'a', b'b', b'c']);
        long(1, &mut input);
        long(4, &mut input);
        input.extend([6, b'd', b'e', b'f']);
        input.extend(SYNC);
        // Per record: root + string value = 128 accounting bytes, +3 data.
        assert_eq!(
            rows(
                Cursor::new(input.clone()),
                ReaderBuilder::new()
                    .with_block_limits(4, 4)
                    .with_batch_size(2)
                    .with_batch_memory_limit(262)
            )
            .unwrap(),
            2
        );
        assert!(
            rows(
                Cursor::new(input.clone()),
                ReaderBuilder::new()
                    .with_block_limits(4, 4)
                    .with_batch_size(2)
                    .with_batch_memory_limit(261)
            )
            .unwrap_err()
            .to_string()
            .contains("decoded batch storage")
        );
        assert_eq!(
            rows(
                Cursor::new(input),
                ReaderBuilder::new()
                    .with_block_limits(4, 4)
                    .with_batch_size(1)
                    .with_batch_memory_limit(131)
            )
            .unwrap(),
            2
        );
    }
    #[test]
    fn nested_zero_width_records_preserve_lengths_in_arrays_maps_and_nulls() {
        let cases = [
            (
                r#"{"type":"record","name":"R","fields":[{"name":"a","type":{"type":"array","items":{"type":"record","name":"E","fields":[]}}}]}"#,
                vec![4, 0],
            ),
            (
                r#"{"type":"record","name":"R","fields":[{"name":"m","type":{"type":"map","values":{"type":"record","name":"E","fields":[]}}}]}"#,
                vec![2, 2, b'k', 0],
            ),
        ];
        for (schema, payload) in cases {
            assert_eq!(
                rows(
                    Cursor::new(ocf(schema, "null", 1, &payload)),
                    ReaderBuilder::new()
                )
                .unwrap(),
                1
            );
        }
        let nullable = r#"{"type":"record","name":"R","fields":[{"name":"e","type":["null",{"type":"record","name":"E","fields":[]}]}]}"#;
        let mut reader = ReaderBuilder::new()
            .with_batch_size(2)
            .build(Cursor::new(ocf(nullable, "null", 3, &[0, 2, 0])))
            .unwrap();
        let first = reader.next().unwrap().unwrap();
        assert_eq!(first.num_rows(), 2);
        assert_eq!(first.column(0).null_count(), 1);
        let second = reader.next().unwrap().unwrap();
        assert_eq!(second.num_rows(), 1);
        assert_eq!(second.column(0).null_count(), 1);
        assert!(reader.next().is_none());
        let empty = r#"{"type":"record","name":"Empty","fields":[]}"#;
        assert_eq!(
            rows(
                Cursor::new(ocf(empty, "null", 3, &[])),
                ReaderBuilder::new()
            )
            .unwrap(),
            3
        );
    }
    #[test]
    fn dense_union_offsets_reset_at_each_arrow_batch_boundary() {
        let schema =
            r#"{"type":"record","name":"R","fields":[{"name":"u","type":["long","string"]}]}"#;
        let input = ocf(schema, "null", 3, &[0, 2, 2, 2, b'z', 0, 4]);
        assert_eq!(
            rows(Cursor::new(input), ReaderBuilder::new().with_batch_size(2)).unwrap(),
            3
        );
    }
    #[test]
    fn explicit_record_limit_does_not_decode_the_unrequested_tail() {
        let input = ocf(LONG_SCHEMA, "null", 2, &[2, 128]);
        assert_eq!(
            rows(
                Cursor::new(input.clone()),
                ReaderBuilder::new().with_record_limit(1)
            )
            .unwrap(),
            1
        );
        assert!(rows(Cursor::new(input), ReaderBuilder::new()).is_err());
        let input = ocf(LONG_SCHEMA, "null", 3, &[2, 4, 6]);
        assert_eq!(
            rows(
                Cursor::new(input),
                ReaderBuilder::new().with_batch_size(2).with_record_limit(3)
            )
            .unwrap(),
            3
        );
    }
    // Exercise both a decoded field and projection's skipper, including the
    // negative-count collection form that upstream can skip only by byte size.
    fn rejected_scalar_and_skipped_containers(logical: &str, raw: &[u8], expected: &str) {
        for container in ["direct", "array", "map"] {
            let (value_type, payload) = match container {
                "direct" => (logical.to_owned(), raw.to_vec()),
                "array" => {
                    let mut payload = vec![1]; // collection count -1
                    long(raw.len() as i64, &mut payload);
                    payload.extend_from_slice(raw);
                    payload.push(0);
                    (format!(r#"{{"type":"array","items":{logical}}}"#), payload)
                }
                _ => {
                    let mut entry = Vec::new();
                    bytes(b"k", &mut entry);
                    entry.extend_from_slice(raw);
                    let mut payload = vec![1]; // collection count -1
                    long(entry.len() as i64, &mut payload);
                    payload.extend(entry);
                    payload.push(0);
                    (format!(r#"{{"type":"map","values":{logical}}}"#), payload)
                }
            };
            let schema = format!(
                r#"{{"type":"record","name":"R","fields":[{{"name":"id","type":"long"}},{{"name":"v","type":{value_type}}}]}}"#
            );
            let mut record = vec![2]; // id = 1
            record.extend(payload);
            for project in [false, true] {
                let builder = if project {
                    ReaderBuilder::new().with_projection(vec![0])
                } else {
                    ReaderBuilder::new()
                };
                let mut reader = builder
                    .build(Cursor::new(ocf(&schema, "null", 1, &record)))
                    .unwrap();
                let error = reader.next().unwrap().unwrap_err().to_string();
                assert!(
                    error.contains(expected),
                    "{container}, projection={project}: {error}"
                );
                assert!(reader.next().is_none());
                assert!(reader.next().is_none());
            }
        }
    }

    #[test]
    fn boolean_wire_values_are_exact_even_when_projected_or_in_sized_collections() {
        use arrow_array::BooleanArray;
        let schema = r#"{"type":"record","name":"R","fields":[{"name":"v","type":"boolean"}]}"#;
        let batch = ReaderBuilder::new()
            .build(Cursor::new(ocf(schema, "null", 2, &[0, 1])))
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        let values = batch
            .column(0)
            .as_any()
            .downcast_ref::<BooleanArray>()
            .unwrap();
        assert!(!values.value(0));
        assert!(values.value(1));
        for invalid in [2, 127, 128, 255] {
            rejected_scalar_and_skipped_containers(r#""boolean""#, &[invalid], "Boolean");
        }
    }

    #[test]
    fn decimal_unscaled_values_fit_precision_in_bytes_fixed_and_skipped_fields() {
        use arrow_array::{Decimal128Array, Decimal256Array};
        use arrow_buffer::i256;
        for precision in [2usize, 38, 76] {
            let bound = i256::from(10).checked_pow(precision as u32).unwrap();
            let max = bound - i256::ONE;
            for fixed in [false, true] {
                let width = match precision {
                    2 => 1,
                    38 => 16,
                    _ => 32,
                };
                let logical = if fixed {
                    format!(
                        r#"{{"type":"fixed","name":"D","size":{width},"logicalType":"decimal","precision":{precision},"scale":0}}"#
                    )
                } else {
                    format!(
                        r#"{{"type":"bytes","logicalType":"decimal","precision":{precision},"scale":0}}"#
                    )
                };
                let schema = format!(
                    r#"{{"type":"record","name":"R","fields":[{{"name":"v","type":{logical}}}]}}"#
                );
                let encode = |value: i256| {
                    let raw = value.to_be_bytes();
                    if fixed {
                        raw[32 - width..].to_vec()
                    } else {
                        let mut payload = Vec::new();
                        bytes(&raw, &mut payload);
                        payload
                    }
                };
                for value in [i256::ZERO, max, -max] {
                    let payload = encode(value);
                    let batch = ReaderBuilder::new()
                        .build(Cursor::new(ocf(&schema, "null", 1, &payload)))
                        .unwrap()
                        .next()
                        .unwrap()
                        .unwrap();
                    if precision <= 38 {
                        assert_eq!(
                            batch
                                .column(0)
                                .as_any()
                                .downcast_ref::<Decimal128Array>()
                                .unwrap()
                                .value(0),
                            value.to_i128().unwrap()
                        );
                    } else {
                        assert_eq!(
                            batch
                                .column(0)
                                .as_any()
                                .downcast_ref::<Decimal256Array>()
                                .unwrap()
                                .value(0),
                            value
                        );
                    }
                }
                for value in [bound, -bound] {
                    rejected_scalar_and_skipped_containers(&logical, &encode(value), "precision");
                }
                if precision == 2 {
                    rejected_scalar_and_skipped_containers(
                        &logical,
                        &encode(i256::from(123)),
                        "precision",
                    );
                    rejected_scalar_and_skipped_containers(
                        &logical,
                        &encode(i256::from(-123)),
                        "precision",
                    );
                }
                let min = match precision {
                    2 => i256::from(i8::MIN),
                    38 => i256::from_i128(i128::MIN),
                    _ => i256::MIN,
                };
                rejected_scalar_and_skipped_containers(&logical, &encode(min), "precision");
            }
        }
    }

    #[test]
    fn unsigned_duration_components_never_wrap_in_arrow_or_projection() {
        use arrow_array::IntervalMonthDayNanoArray;
        let logical = r#"{"type":"fixed","name":"D","size":12,"logicalType":"duration"}"#;
        let schema =
            format!(r#"{{"type":"record","name":"R","fields":[{{"name":"v","type":{logical}}}]}}"#);
        let encode = |months: u32, days: u32, millis: u32| {
            [
                months.to_le_bytes(),
                days.to_le_bytes(),
                millis.to_le_bytes(),
            ]
            .concat()
        };
        for (months, days, millis) in [
            (0, 0, 0),
            (1, 2, 3),
            (i32::MAX as u32, i32::MAX as u32, u32::MAX),
        ] {
            let batch = ReaderBuilder::new()
                .build(Cursor::new(ocf(
                    &schema,
                    "null",
                    1,
                    &encode(months, days, millis),
                )))
                .unwrap()
                .next()
                .unwrap()
                .unwrap();
            let value = batch
                .column(0)
                .as_any()
                .downcast_ref::<IntervalMonthDayNanoArray>()
                .unwrap()
                .value(0);
            assert_eq!(value.months, months as i32);
            assert_eq!(value.days, days as i32);
            assert_eq!(value.nanoseconds, i64::from(millis) * 1_000_000);
        }
        for (months, days) in [
            (i32::MAX as u32 + 1, 0),
            (u32::MAX, 0),
            (0, i32::MAX as u32 + 1),
            (0, u32::MAX),
        ] {
            rejected_scalar_and_skipped_containers(
                logical,
                &encode(months, days, 0),
                "Avro duration",
            );
        }
    }

    #[test]
    fn projected_sized_collections_preserve_alignment_and_exact_shared_budgets() {
        let decimal = r#"{"type":"bytes","logicalType":"decimal","precision":2,"scale":0}"#;
        for (kind, raw, accounted) in [
            ("array", vec![2, 99, 2, 157], 322),
            ("map", vec![2, b'a', 2, 99, 2, b'b', 2, 157], 324),
        ] {
            let child = if kind == "array" { "items" } else { "values" };
            let schema = format!(
                r#"{{"type":"record","name":"R","fields":[{{"name":"skip","type":{{"type":"{kind}","{child}":{decimal}}}}},{{"name":"keep","type":"long"}}]}}"#
            );
            let payload = |extent: usize| {
                let mut payload = vec![3]; // count -2, then exact declared byte extent
                long(extent as i64, &mut payload);
                payload.extend_from_slice(&raw);
                payload.extend([0, 84]); // terminator, then kept LONG 42
                payload
            };
            let input = ocf(&schema, "null", 1, &payload(raw.len()));
            let mut reader = ReaderBuilder::new()
                .with_projection(vec![1])
                .with_decode_limits(1, 2, 1)
                .with_decode_work_limit(5)
                .with_batch_memory_limit(accounted)
                .build(Cursor::new(input.clone()))
                .unwrap();
            let batch = reader.next().unwrap().unwrap();
            assert_eq!(
                batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap()
                    .value(0),
                42
            );
            assert!(reader.next().is_none());
            for builder in [
                ReaderBuilder::new().with_decode_work_limit(4),
                ReaderBuilder::new().with_batch_memory_limit(accounted - 1),
                ReaderBuilder::new().with_decode_limits(1, 1, 1),
            ] {
                let mut reader = builder
                    .with_projection(vec![1])
                    .build(Cursor::new(input.clone()))
                    .unwrap();
                assert!(reader.next().unwrap().is_err());
                assert!(reader.next().is_none());
            }
            for extent in [0, raw.len() + 1] {
                let mut reader = ReaderBuilder::new()
                    .with_projection(vec![1])
                    .build(Cursor::new(ocf(&schema, "null", 1, &payload(extent))))
                    .unwrap();
                assert!(
                    reader
                        .next()
                        .unwrap()
                        .unwrap_err()
                        .to_string()
                        .contains("declared byte size")
                );
                assert!(reader.next().is_none());
            }
        }
    }
}
