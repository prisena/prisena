//! An isolated probe of published Arrow Avro on the application's engine cohort.

#[cfg(test)]
mod tests {
    use std::io::{self, BufRead, Cursor, Read};
    use std::sync::Arc;

    use arrow_array::Int64Array;
    use arrow_avro::compression::CompressionCodec;
    use arrow_avro::reader::ReaderBuilder;
    use arrow_avro::writer::{WriterBuilder, format::AvroOcfFormat};
    use arrow_schema::{DataType, Field, Schema};
    use datafusion::prelude::SessionContext;

    const SCHEMA: &[u8] =
        br#"{"type":"record","name":"probe","fields":[{"name":"value","type":"long"}]}"#;
    const MARKER: [u8; 16] = [
        0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xab, 0xac, 0xad, 0xae,
        0xaf,
    ];

    fn long(bytes: &mut Vec<u8>, value: i64) {
        let mut value = ((value << 1) ^ (value >> 63)) as u64;
        while value >= 128 {
            bytes.push((value as u8 & 127) | 128);
            value >>= 7;
        }
        bytes.push(value as u8);
    }

    fn encoded_bytes(bytes: &mut Vec<u8>, value: &[u8]) {
        long(bytes, value.len() as i64);
        bytes.extend_from_slice(value);
    }

    fn ocf(
        schema: &[u8],
        codec: Option<&[u8]>,
        count: i64,
        payload: &[u8],
    ) -> (Vec<u8>, usize, usize) {
        let mut bytes = b"Obj\x01".to_vec();
        long(&mut bytes, if codec.is_some() { 2 } else { 1 });
        encoded_bytes(&mut bytes, b"avro.schema");
        encoded_bytes(&mut bytes, schema);
        if let Some(codec) = codec {
            encoded_bytes(&mut bytes, b"avro.codec");
            encoded_bytes(&mut bytes, codec);
        }
        long(&mut bytes, 0);
        let header_sync = bytes.len();
        bytes.extend_from_slice(&MARKER);
        long(&mut bytes, count);
        encoded_bytes(&mut bytes, payload);
        let block_sync = bytes.len();
        bytes.extend_from_slice(&MARKER);
        (bytes, header_sync, block_sync)
    }

    fn fixture() -> Vec<u8> {
        ocf(SCHEMA, None, 3, &[2, 4, 6]).0
    }

    fn batches(bytes: Vec<u8>) -> Vec<arrow_array::RecordBatch> {
        ReaderBuilder::new()
            .build(Cursor::new(bytes))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    }

    #[test]
    fn published_reader_outputs_current_arrow_batches() {
        let batches = batches(fixture());
        assert_eq!(batches.len(), 1);
        let values = batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        assert_eq!(values.values(), &[1, 2, 3]);
    }

    #[tokio::test]
    async fn current_datafusion_can_query_published_reader_batches() {
        let batches = batches(fixture());
        let ctx = SessionContext::new();
        ctx.register_batch("data", batches[0].clone()).unwrap();
        let result = ctx
            .sql("SELECT SUM(value) AS total FROM data")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        assert_eq!(
            result[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            6
        );
    }

    #[test]
    fn enabled_codec_roundtrips() {
        let schema = Schema::new(vec![Field::new("value", DataType::Int64, false)]);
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
                .build::<_, AvroOcfFormat>(Vec::new())
                .unwrap();
            writer.write(&batch).unwrap();
            writer.finish().unwrap();
            let decoded = batches(writer.into_inner());
            assert_eq!(decoded[0].columns(), batch.columns(), "{codec:?}");
        }
    }

    struct Fragmented<'a> {
        bytes: &'a [u8],
        position: usize,
        boundary: usize,
    }

    impl BufRead for Fragmented<'_> {
        fn fill_buf(&mut self) -> io::Result<&[u8]> {
            let end = if self.position < self.boundary {
                self.boundary
            } else {
                self.bytes.len()
            };
            Ok(&self.bytes[self.position..end])
        }

        fn consume(&mut self, amount: usize) {
            self.position += amount;
        }
    }

    impl Read for Fragmented<'_> {
        fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
            let source = self.fill_buf()?;
            let size = target.len().min(source.len());
            target[..size].copy_from_slice(&source[..size]);
            self.consume(size);
            Ok(size)
        }
    }

    // These three tests document deficiencies in the published baseline. Passing
    // them is not a security gate; a production checked reader must invert them.
    #[test]
    fn published_baseline_corrupts_fragmented_header_sync() {
        let (bytes, header_sync, _) = ocf(SCHEMA, None, 3, &[2, 4, 6]);
        for split in 1..16 {
            let input = Fragmented {
                bytes: &bytes,
                position: 0,
                boundary: header_sync + split,
            };
            let reader = ReaderBuilder::new().build(input).unwrap();
            assert_ne!(reader.avro_header().sync(), MARKER, "split {split}");
        }
    }

    #[test]
    fn published_baseline_accepts_corrupt_repeated_marker() {
        let (mut bytes, _, block_sync) = ocf(SCHEMA, None, 3, &[2, 4, 6]);
        bytes[block_sync + 7] ^= 0x80;
        assert_eq!(batches(bytes)[0].num_rows(), 3);
    }

    #[test]
    fn published_baseline_panics_on_short_snappy_checksum() {
        let (bytes, _, _) = ocf(SCHEMA, Some(b"snappy"), 1, &[0, 0, 0]);
        let outcome = std::panic::catch_unwind(|| {
            let mut reader = ReaderBuilder::new().build(Cursor::new(bytes)).unwrap();
            reader.next()
        });
        assert!(outcome.is_err());
    }

    #[test]
    fn published_reader_rejects_extreme_zero_width_array_count() {
        let schema = br#"{"type":"record","name":"probe","fields":[{"name":"value","type":{"type":"array","items":"null"}}]}"#;
        let mut payload = Vec::new();
        long(&mut payload, i64::MAX);
        long(&mut payload, 0);
        let (bytes, _, _) = ocf(schema, None, 1, &payload);
        let error = ReaderBuilder::new()
            .build(Cursor::new(bytes))
            .unwrap()
            .next()
            .unwrap()
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Capacity overflow when decoding array/map item blocks")
        );
    }

    #[test]
    fn nullable_and_dense_union_mappings() {
        for union in [r#"["null","long"]"#, r#"["long","null"]"#] {
            let schema = format!(
                r#"{{"type":"record","name":"probe","fields":[{{"name":"value","type":{union}}}]}}"#
            );
            let payload: &[u8] = if union.starts_with(r#"["null""#) {
                &[2, 14, 0]
            } else {
                &[0, 14, 2]
            };
            let decoded = batches(ocf(schema.as_bytes(), None, 2, payload).0);
            assert_eq!(decoded[0].schema().field(0).data_type(), &DataType::Int64);
            assert!(decoded[0].schema().field(0).is_nullable());
        }
        let schema = br#"{"type":"record","name":"probe","fields":[{"name":"value","type":["int","string"]}]}"#;
        let decoded = batches(ocf(schema, None, 2, &[0, 14, 2, 2, b'x']).0);
        assert!(matches!(
            decoded[0].schema().field(0).data_type(),
            DataType::Union(_, arrow_schema::UnionMode::Dense)
        ));
    }
}
