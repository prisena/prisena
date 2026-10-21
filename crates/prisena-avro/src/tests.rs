use super::*;
use crate::test_support::{DEMO_SCHEMA, SYNC, demo_avro_bytes, encode_bytes, encode_long, ocf};
use arrow_array::{Array, BooleanArray, Float64Array, Int64Array, RecordBatchReader, StringArray};
use arrow_schema::DataType;
use std::io::{Cursor, Read, Seek, SeekFrom};

fn capture(bytes: &[u8], budget: &AvroOpenBudget) -> Result<AvroInspection, String> {
    inspect(
        &mut Cursor::new(bytes),
        bytes.len() as u64,
        budget,
        &mut || Ok(()),
    )
}
fn sample() -> (Vec<u8>, AvroInspection) {
    let bytes = demo_avro_bytes();
    let result = capture(&bytes, &AvroOpenBudget::default()).unwrap();
    (bytes, result)
}

#[test]
fn deterministic_fixture_has_real_framing_and_mixed_nullable_rows() {
    let (bytes, inspection) = sample();
    assert_eq!(demo_avro_bytes(), bytes);
    assert_eq!(inspection.total_rows, 3);
    assert_eq!(inspection.compression, "null");
    assert_eq!(inspection.sync, SYNC);
    assert_eq!(inspection.writer_schema, DEMO_SCHEMA);
    assert_eq!(inspection.blocks.len(), 1);
    let block = &inspection.blocks[0];
    assert_eq!(block.offset, inspection.header_bytes);
    assert_eq!(block.payload_offset, block.offset + block.header_bytes);
    assert_eq!(block.sync_offset, block.payload_offset + block.stored_bytes);
    assert_eq!(block.sync_offset + 16, bytes.len() as u64);
    assert_eq!(
        inspection.source_bytes,
        inspection.header_bytes + block.header_bytes + 16
    );
    let schema = arrow_schema(&inspection).unwrap();
    assert_eq!(schema.fields().len(), 4);
    assert_eq!(schema.field(0).data_type(), &DataType::Int64);
    let mut reader = read_batches(
        Cursor::new(bytes),
        &inspection,
        AvroReadBudget::default(),
        None,
        || Ok(()),
    )
    .unwrap();
    assert_eq!(reader.schema(), schema);
    let batch = reader.next().unwrap().unwrap();
    assert_eq!(batch.num_rows(), 3);
    assert_eq!(
        batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .values()
            .as_ref(),
        &[1, 2, 3]
    );
    assert_eq!(
        batch
            .column(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        vec![Some("alpha"), Some("beta"), Some("gamma")]
    );
    assert_eq!(
        batch
            .column(2)
            .as_any()
            .downcast_ref::<BooleanArray>()
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        vec![Some(true), None, Some(false)]
    );
    assert_eq!(
        batch
            .column(3)
            .as_any()
            .downcast_ref::<Float64Array>()
            .unwrap()
            .values()
            .as_ref(),
        &[1.5, 2.5, 3.5]
    );
    assert!(reader.next().is_none());
}

#[test]
fn open_seeks_past_payload_without_reading_it() {
    let (bytes, inspection) = sample();
    struct MetadataOnly {
        source: Cursor<Vec<u8>>,
        payload: std::ops::Range<u64>,
    }
    impl Read for MetadataOnly {
        fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
            if self.payload.contains(&self.source.position()) {
                return Err(std::io::Error::other("payload read forbidden"));
            }
            self.source.read(output)
        }
    }
    impl Seek for MetadataOnly {
        fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
            self.source.seek(from)
        }
    }
    let block = &inspection.blocks[0];
    let mut source = MetadataOnly {
        source: Cursor::new(bytes.clone()),
        payload: block.payload_offset..block.sync_offset,
    };
    assert_eq!(
        inspect(
            &mut source,
            bytes.len() as u64,
            &AvroOpenBudget::default(),
            &mut || Ok(())
        )
        .unwrap(),
        inspection
    );
}

#[test]
fn all_open_byte_count_and_retention_bounds_have_exact_and_one_smaller_cases() {
    let (bytes, inspection) = sample();
    for (name, exact) in [
        ("source", inspection.source_bytes),
        ("header", inspection.header_bytes),
        ("retained", inspection.retained_bytes()),
        ("schema", inspection.schema.len() as u64),
        ("blocks", inspection.blocks.len() as u64),
        ("stored", inspection.blocks[0].stored_bytes),
        ("records", 3),
    ] {
        let set = |limit: u64| {
            let mut b = AvroOpenBudget::default();
            match name {
                "source" => b.max_source_bytes = limit,
                "header" => b.max_header_bytes = limit as usize,
                "retained" => b.max_retained_bytes = limit,
                "schema" => b.max_schema_nodes = limit as usize,
                "blocks" => b.max_blocks = limit as usize,
                "stored" => b.max_stored_block_bytes = limit,
                "records" => {
                    b.max_records_per_block = limit;
                    b.max_total_records = limit;
                }
                _ => unreachable!(),
            }
            b
        };
        assert!(capture(&bytes, &set(exact)).is_ok(), "exact {name}");
        assert!(
            capture(&bytes, &set(exact - 1)).is_err(),
            "one smaller {name}"
        );
    }
}

#[test]
fn framing_rejects_overflow_negative_lengths_truncation_and_bad_sync() {
    let (valid, _) = sample();
    // A complete Header with no Blocks is a valid empty OCF; all other cuts fail.
    let header_len = capture(&valid, &AvroOpenBudget::default())
        .unwrap()
        .header_bytes as usize;
    for at in 0..valid.len() {
        if at == header_len {
            continue;
        }
        assert!(
            capture(&valid[..at], &AvroOpenBudget::default()).is_err(),
            "truncated at {at}"
        );
    }
    let mut bad = valid.clone();
    *bad.last_mut().unwrap() ^= 1;
    assert!(
        capture(&bad, &AvroOpenBudget::default())
            .unwrap_err()
            .contains("sync marker")
    );
    for (count, size) in [(-1, 0), (1, -1), (i64::MAX, 0), (1, i64::MAX)] {
        let mut bytes = valid[..header_len].to_vec();
        encode_long(count, &mut bytes);
        encode_long(size, &mut bytes);
        assert!(capture(&bytes, &AvroOpenBudget::default()).is_err());
    }
    let mut bytes = valid[..header_len].to_vec();
    bytes.extend([255; 10]);
    assert!(
        capture(&bytes, &AvroOpenBudget::default())
            .unwrap_err()
            .contains("varint overflow")
    );
}

#[test]
fn negative_metadata_blocks_require_exact_length_and_unique_utf8_keys() {
    let mut entry = Vec::new();
    encode_bytes(b"avro.schema", &mut entry);
    encode_bytes(DEMO_SCHEMA.as_bytes(), &mut entry);
    for mismatch in [0, 1] {
        let mut bytes = b"Obj\x01".to_vec();
        encode_long(-1, &mut bytes);
        encode_long((entry.len() + mismatch) as i64, &mut bytes);
        bytes.extend(&entry);
        encode_long(0, &mut bytes);
        bytes.extend(SYNC);
        assert_eq!(
            capture(&bytes, &AvroOpenBudget::default()).is_ok(),
            mismatch == 0
        );
    }
    let mut bytes = b"Obj\x01".to_vec();
    encode_long(2, &mut bytes);
    bytes.extend(&entry);
    bytes.extend(&entry);
    encode_long(0, &mut bytes);
    bytes.extend(SYNC);
    assert!(
        capture(&bytes, &AvroOpenBudget::default())
            .unwrap_err()
            .contains("repeats metadata")
    );
    let mut bytes = b"Obj\x01".to_vec();
    encode_long(1, &mut bytes);
    encode_bytes(&[255], &mut bytes);
    encode_bytes(b"x", &mut bytes);
    encode_long(0, &mut bytes);
    bytes.extend(SYNC);
    assert!(
        capture(&bytes, &AvroOpenBudget::default())
            .unwrap_err()
            .contains("UTF-8")
    );
}

#[test]
fn metadata_counts_header_strings_and_schema_nesting_are_bounded() {
    let (bytes, _) = sample();
    let budget = AvroOpenBudget {
        max_metadata_entries: 1,
        ..Default::default()
    };
    assert!(
        capture(&bytes, &budget)
            .unwrap_err()
            .contains("metadata entry")
    );
    let budget = AvroOpenBudget {
        max_string_bytes: 10,
        ..Default::default()
    };
    assert!(
        capture(&bytes, &budget)
            .unwrap_err()
            .contains("metadata key")
    );
    let budget = AvroOpenBudget {
        max_schema_depth: 2,
        ..Default::default()
    };
    assert!(
        capture(&bytes, &budget)
            .unwrap_err()
            .contains("type nesting")
    );
    let mut bytes = b"Obj\x01".to_vec();
    encode_long(i64::MIN, &mut bytes);
    assert!(
        capture(&bytes, &AvroOpenBudget::default())
            .unwrap_err()
            .contains("metadata entry")
    );
    let invalid = [
        r#"{"type":"record","name":"R","fields":[],"name":"Again"}"#,
        r#"{"type":"record","name":"R","fields":[],"n\u0061me":"Again"}"#,
    ];
    for schema in invalid {
        assert!(
            capture(&ocf(schema, "null", &[]), &AvroOpenBudget::default())
                .unwrap_err()
                .contains("repeats an object key")
        );
    }
}

#[test]
fn nested_named_and_recursive_schema_evidence_is_preserved_without_expansion() {
    let schema = r#"{"type":"record","name":"root.R","fields":[{"name":"nested","type":{"type":"record","name":"N","fields":[{"name":"n","type":"long"}]}},{"name":"again","type":"N"},{"name":"next","type":["null","root.R"]},{"name":"values","type":{"type":"map","values":{"type":"array","items":"string"}}}]}"#;
    let result = capture(&ocf(schema, "null", &[]), &AvroOpenBudget::default()).unwrap();
    assert_eq!(result.writer_schema, schema);
    let again = result.schema.iter().find(|n| n.name == "again").unwrap();
    assert_eq!(again.kind, "reference");
    assert_eq!(again.full_name.as_deref(), Some("root.N"));
    assert!(again.reference.is_some());
    assert!(
        result
            .schema
            .iter()
            .any(|n| n.full_name.as_deref() == Some("root.R") && n.reference == Some(0))
    );
    assert!(
        result
            .schema
            .iter()
            .any(|n| n.kind == "union" && n.nullable)
    );
    assert!(result.schema.iter().any(|n| n.kind == "map"));
    assert!(result.schema.iter().any(|n| n.kind == "array"));
    assert!(arrow_schema(&result).unwrap_err().contains("recursive"));
}

#[test]
fn malformed_type_graphs_fail_but_unsupported_row_shapes_stay_inspectable() {
    for schema in [
        r#"{"type":"record","name":"R","fields":[{"name":"a","type":"Missing"}]}"#,
        r#"{"type":"record","name":"R","fields":[{"name":"a","type":"long"},{"name":"a","type":"int"}]}"#,
        r#"["long","long"]"#,
        r#"["null",["long","string"]]"#,
        r#"{"type":"fixed","name":"F","size":-1}"#,
    ] {
        assert!(
            capture(&ocf(schema, "null", &[]), &AvroOpenBudget::default()).is_err(),
            "{schema}"
        );
    }
    let scalar = capture(&ocf(r#""long""#, "null", &[]), &AvroOpenBudget::default()).unwrap();
    assert!(
        arrow_schema(&scalar)
            .unwrap_err()
            .contains("top-level record")
    );
    let huge = r#"{"type":"record","name":"R","fields":[{"name":"f","type":{"type":"fixed","name":"F","size":4294967296}}]}"#;
    let inspection = capture(&ocf(huge, "null", &[]), &AvroOpenBudget::default()).unwrap();
    assert!(
        arrow_schema(&inspection)
            .unwrap_err()
            .contains("fixed width")
    );
}

#[test]
fn row_schema_expansion_is_admitted_before_arrow_builders_allocate() {
    let mut fields = String::from(
        r#"{"name":"n0","type":{"type":"record","name":"N0","fields":[{"name":"v","type":"long"}]}}"#,
    );
    for n in 1..14 {
        fields.push_str(&format!(r#",{{"name":"n{n}","type":{{"type":"record","name":"N{n}","fields":[{{"name":"a","type":"N{}"}},{{"name":"b","type":"N{}"}}]}}}}"#, n - 1, n - 1));
    }
    let schema = format!(r#"{{"type":"record","name":"Root","fields":[{fields}]}}"#);
    let result = capture(&ocf(&schema, "null", &[]), &AvroOpenBudget::default()).unwrap();
    assert!(result.schema.len() < 100);
    assert!(
        arrow_schema(&result)
            .unwrap_err()
            .contains("expanded row schema")
    );
}

#[test]
fn preview_prefix_is_explicit_and_full_scan_never_silently_truncates() {
    let (bytes, inspection) = sample();
    let budget = AvroReadBudget {
        max_rows: 2,
        batch_size: 1,
        ..Default::default()
    };
    assert!(
        read_batches(
            Cursor::new(bytes.clone()),
            &inspection,
            budget.clone(),
            None,
            || Ok(())
        )
        .is_err()
    );
    let reader = read_batches(
        Cursor::new(bytes.clone()),
        &inspection,
        budget.clone(),
        Some(2),
        || Ok(()),
    )
    .unwrap();
    let batches = reader.collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(batches.iter().map(|b| b.num_rows()).sum::<usize>(), 2);
    let mut reader =
        read_batches(Cursor::new(bytes), &inspection, budget, Some(0), || Ok(())).unwrap();
    assert!(reader.next().is_none());
}

#[test]
fn reader_enforces_header_identity_source_ceiling_and_cancellation() {
    let (bytes, inspection) = sample();
    let mut changed = bytes.clone();
    changed[4] ^= 2;
    assert!(
        read_batches(
            Cursor::new(changed),
            &inspection,
            AvroReadBudget::default(),
            None,
            || Ok(())
        )
        .err()
        .unwrap()
        .contains("Header changed")
    );
    for cap in [bytes.len() as u64, bytes.len() as u64 - 1] {
        let budget = AvroReadBudget {
            max_source_bytes: cap,
            ..Default::default()
        };
        let result = read_batches(
            Cursor::new(bytes.clone()),
            &inspection,
            budget,
            None,
            || Ok(()),
        )
        .unwrap()
        .collect::<Result<Vec<_>, _>>();
        assert_eq!(result.is_ok(), cap == bytes.len() as u64);
    }
    assert!(
        read_batches(
            Cursor::new(bytes.clone()),
            &inspection,
            AvroReadBudget::default(),
            None,
            || Err("canceled".into())
        )
        .err()
        .unwrap()
        .contains("canceled")
    );
    let mut checks = 0;
    assert!(
        inspect(
            &mut Cursor::new(bytes.clone()),
            bytes.len() as u64,
            &AvroOpenBudget::default(),
            &mut || {
                checks += 1;
                if checks >= 12 {
                    Err("canceled".into())
                } else {
                    Ok(())
                }
            }
        )
        .unwrap_err()
        .contains("canceled")
    );
}

#[test]
fn reader_error_terminates_and_validates_decoded_record_counts() {
    let schema = r#"{"type":"record","name":"R","fields":[{"name":"v","type":"long"}]}"#;
    for (count, payload) in [(2, vec![2]), (1, vec![2, 4])] {
        let input = ocf(schema, "null", &[(count, payload)]);
        let inspection = capture(&input, &AvroOpenBudget::default()).unwrap();
        let mut reader = read_batches(
            Cursor::new(input),
            &inspection,
            AvroReadBudget::default(),
            None,
            || Ok(()),
        )
        .unwrap();
        assert!(reader.next().unwrap().is_err());
        assert!(reader.next().is_none());
        assert!(reader.next().is_none());
    }
}

#[test]
fn source_framing_can_describe_zero_byte_records_under_explicit_record_limits() {
    let schema = r#"{"type":"record","name":"R","fields":[{"name":"v","type":"null"}]}"#;
    let input = ocf(schema, "null", &[(3, vec![])]);
    let inspection = capture(&input, &AvroOpenBudget::default()).unwrap();
    let batches = read_batches(
        Cursor::new(input),
        &inspection,
        AvroReadBudget {
            max_rows: 3,
            max_records_per_block: 3,
            batch_size: 2,
            ..Default::default()
        },
        None,
        || Ok(()),
    )
    .unwrap()
    .collect::<Result<Vec<_>, _>>()
    .unwrap();
    assert_eq!(batches.iter().map(|b| b.num_rows()).sum::<usize>(), 3);
    assert!(
        batches
            .iter()
            .all(|b| b.column(0).logical_null_count() == b.num_rows())
    );
}

#[test]
fn nested_collections_named_types_binary_and_logical_types_decode_real_values() {
    let schema = r#"{"type":"record","name":"R","fields":[{"name":"nullable","type":["long","null"]},{"name":"list","type":{"type":"array","items":"long"}},{"name":"map","type":{"type":"map","values":"string"}},{"name":"enum","type":{"type":"enum","name":"E","symbols":["A","B"]}},{"name":"fixed","type":{"type":"fixed","name":"F","size":2}},{"name":"nested","type":{"type":"record","name":"N","fields":[{"name":"v","type":"string"}]}},{"name":"again","type":"N"},{"name":"decimal","type":{"type":"bytes","logicalType":"decimal","precision":8,"scale":2}},{"name":"date","type":{"type":"int","logicalType":"date"}},{"name":"timestamp","type":{"type":"long","logicalType":"timestamp-millis"}},{"name":"union","type":["int","string"]}]}"#;
    let mut payload = vec![0, 84, 4, 2, 4, 0, 2];
    encode_bytes(b"k", &mut payload);
    encode_bytes(b"v", &mut payload);
    payload.push(0);
    payload.extend([2, 1, 2]);
    encode_bytes(b"x", &mut payload);
    encode_bytes(b"y", &mut payload);
    encode_bytes(&[123], &mut payload);
    payload.extend([2, 10, 2]);
    encode_bytes(b"z", &mut payload);
    let input = ocf(schema, "null", &[(1, payload)]);
    let inspection = capture(&input, &AvroOpenBudget::default()).unwrap();
    let schema = arrow_schema(&inspection).unwrap();
    assert!(matches!(schema.field(1).data_type(), DataType::List(_)));
    assert!(matches!(schema.field(2).data_type(), DataType::Map(_, _)));
    assert!(matches!(
        schema.field(3).data_type(),
        DataType::Dictionary(_, _)
    ));
    assert_eq!(schema.field(4).data_type(), &DataType::FixedSizeBinary(2));
    assert!(matches!(schema.field(5).data_type(), DataType::Struct(_)));
    assert!(matches!(schema.field(6).data_type(), DataType::Struct(_)));
    assert_eq!(schema.field(7).data_type(), &DataType::Decimal128(8, 2));
    assert_eq!(schema.field(8).data_type(), &DataType::Date32);
    assert!(matches!(
        schema.field(9).data_type(),
        DataType::Timestamp(_, _)
    ));
    assert!(matches!(
        schema.field(10).data_type(),
        DataType::Union(_, _)
    ));
    let mut reader = read_batches(
        Cursor::new(input),
        &inspection,
        AvroReadBudget::default(),
        None,
        || Ok(()),
    )
    .unwrap();
    let batch = reader.next().unwrap().unwrap();
    assert_eq!(batch.num_rows(), 1);
    assert_eq!(
        batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        42
    );
    assert_eq!(
        batch
            .column(7)
            .as_any()
            .downcast_ref::<arrow_array::Decimal128Array>()
            .unwrap()
            .value(0),
        123
    );
    assert_eq!(
        batch
            .column(3)
            .as_any()
            .downcast_ref::<arrow_array::DictionaryArray<arrow_array::types::Int32Type>>()
            .unwrap()
            .keys()
            .value(0),
        1
    );
    assert!(reader.next().is_none());
}

#[test]
fn six_codecs_are_captured_without_payload_decode_and_read_with_exact_block_bounds() {
    use arrow_avro::{
        compression::CompressionCodec,
        writer::{WriterBuilder, format::AvroOcfFormat},
    };
    use arrow_schema::{Field, Schema};
    use std::sync::Arc;
    let schema = Schema::new(vec![Field::new("id", DataType::Int64, false)]);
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
        let input = writer.into_inner();
        let inspection = capture(&input, &AvroOpenBudget::default()).unwrap();
        assert_eq!(inspection.total_rows, 3);
        let stored = inspection.blocks[0].stored_bytes as usize;
        let block = &inspection.blocks[0];
        let payload = &input[block.payload_offset as usize..block.sync_offset as usize];
        let decoded =
            decode_block_payload(&inspection, payload, &AvroReadBudget::default(), || Ok(()))
                .unwrap();
        assert_eq!(decoded, [2, 4, 6]);
        let small = AvroReadBudget {
            max_decoded_block_bytes: 2,
            ..Default::default()
        };
        assert!(decode_block_payload(&inspection, payload, &small, || Ok(())).is_err());
        for (limit, valid) in [(3, true), (2, false)] {
            let budget = AvroReadBudget {
                max_stored_block_bytes: stored,
                max_decoded_block_bytes: limit,
                ..Default::default()
            };
            let result = read_batches(
                Cursor::new(input.clone()),
                &inspection,
                budget,
                None,
                || Ok(()),
            )
            .unwrap()
            .collect::<Result<Vec<_>, _>>();
            assert_eq!(result.is_ok(), valid, "{codec:?} decoded limit {limit}");
        }
    }
}

#[test]
fn full_scan_rejects_early_eof_even_when_only_zero_record_blocks_disappear() {
    let schema = r#"{"type":"record","name":"R","fields":[{"name":"v","type":"long"}]}"#;
    let input = ocf(schema, "null", &[(1, vec![2]), (0, vec![])]);
    let inspection = capture(&input, &AvroOpenBudget::default()).unwrap();
    let at = inspection.blocks[1].offset as usize;
    let mut reader = read_batches(
        Cursor::new(input[..at].to_vec()),
        &inspection,
        AvroReadBudget::default(),
        None,
        || Ok(()),
    )
    .unwrap();
    assert!(reader.next().unwrap().is_err());
    assert!(reader.next().is_none());
}

#[test]
fn row_decode_checkpoint_can_interrupt_work_without_source_reads() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let schema = r#"{"type":"record","name":"R","fields":[{"name":"n","type":{"type":"array","items":"null"}}]}"#;
    let mut payload = vec![];
    encode_long(100_000, &mut payload);
    payload.push(0);
    let input = ocf(schema, "null", &[(1, payload)]);
    let inspection = capture(&input, &AvroOpenBudget::default()).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let state = calls.clone();
    let mut reader = read_batches(
        Cursor::new(input),
        &inspection,
        AvroReadBudget::default(),
        None,
        move || {
            if state.fetch_add(1, Ordering::SeqCst) >= 5 {
                Err("cancel CPU work".into())
            } else {
                Ok(())
            }
        },
    )
    .unwrap();
    assert!(
        reader
            .next()
            .unwrap()
            .unwrap_err()
            .to_string()
            .contains("cancel CPU work")
    );
    assert!(reader.next().is_none());
    assert_eq!(calls.load(Ordering::SeqCst), 6);
}

#[test]
fn repeated_named_enum_metadata_is_bounded_before_dependency_clones() {
    let symbols = (0..100)
        .map(|n| format!("S{n}_{}", "x".repeat(1024)))
        .collect::<Vec<_>>();
    let symbols = serde_json::to_string(&symbols).unwrap();
    let mut fields = format!(
        r#"{{"name":"definition","type":{{"type":"enum","name":"E","symbols":{symbols}}}}}"#
    );
    for n in 0..50 {
        fields.push_str(&format!(r#",{{"name":"reference{n}","type":"E"}}"#));
    }
    let schema = format!(r#"{{"type":"record","name":"R","fields":[{fields}]}}"#);
    let input = ocf(&schema, "null", &[]);
    let inspection = capture(&input, &AvroOpenBudget::default()).unwrap();
    assert!(inspection.schema.len() < 100);
    assert!(schema.len() < 128 * 1024);
    assert!(
        arrow_schema(&inspection)
            .unwrap_err()
            .contains("schema metadata exceeds")
    );
}

#[test]
fn expanded_schema_byte_admission_has_exact_and_one_smaller_boundaries() {
    let (bytes, inspection) = sample();
    let logical = inspection
        .schema
        .iter()
        .map(|node| {
            node.name.len()
                + node.path.len()
                + node.full_name.as_ref().map_or(0, String::len)
                + node.logical_type.as_ref().map_or(0, String::len)
                + node
                    .attributes
                    .iter()
                    .map(|(k, v)| k.len() + v.len())
                    .sum::<usize>()
        })
        .sum::<usize>();
    for limit in [logical, logical - 1] {
        let budget = AvroReadBudget {
            max_expanded_schema_bytes: limit,
            ..Default::default()
        };
        assert_eq!(
            read_batches(
                Cursor::new(bytes.clone()),
                &inspection,
                budget,
                None,
                || Ok(())
            )
            .is_ok(),
            limit == logical
        );
    }
    let doc = "d".repeat(32 * 1024);
    let mut fields = format!(
        r#"{{"name":"definition","type":{{"type":"record","name":"N","doc":"{doc}","fields":[{{"name":"v","type":"null"}}]}}}}"#
    );
    for n in 0..130 {
        fields.push_str(&format!(r#",{{"name":"reference{n}","type":"N"}}"#));
    }
    let schema = format!(r#"{{"type":"record","name":"R","fields":[{fields}]}}"#);
    let inspection = capture(&ocf(&schema, "null", &[]), &AvroOpenBudget::default()).unwrap();
    assert!(
        arrow_schema(&inspection)
            .unwrap_err()
            .contains("schema metadata exceeds")
    );
}

#[cfg(feature = "test-support")]
#[test]
fn rich_fixture_round_trips_every_shape_and_all_blocks_deterministically() {
    for codec in ["null", "deflate"] {
        let bytes = crate::test_support::rich_avro_bytes(1025, 5, codec).unwrap();
        assert_eq!(
            bytes,
            crate::test_support::rich_avro_bytes(1025, 5, codec).unwrap()
        );
        let inspection = capture(&bytes, &AvroOpenBudget::default()).unwrap();
        assert_eq!(inspection.blocks.len(), 205);
        assert_eq!(inspection.total_rows, 1025);
        let batches = read_batches(
            Cursor::new(bytes),
            &inspection,
            AvroReadBudget::default(),
            None,
            || Ok(()),
        )
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
        assert_eq!(batches.iter().map(|b| b.num_rows()).sum::<usize>(), 1025);
        let sum = batches
            .iter()
            .flat_map(|b| {
                b.column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap()
                    .values()
            })
            .sum::<i64>();
        assert_eq!(sum, 525825);
        assert!(batches.iter().all(|b| b.num_columns() == 15));
    }
}

#[test]
fn prefix_stops_before_decoding_a_malformed_tail() {
    let schema = r#"{"type":"record","name":"R","fields":[{"name":"v","type":"long"}]}"#;
    let bytes = ocf(schema, "null", &[(2, vec![2, 128])]);
    let inspection = capture(&bytes, &AvroOpenBudget::default()).unwrap();
    let batches = read_batches(
        Cursor::new(bytes),
        &inspection,
        AvroReadBudget::default(),
        Some(1),
        || Ok(()),
    )
    .unwrap()
    .collect::<Result<Vec<_>, _>>()
    .unwrap();
    assert_eq!(batches.iter().map(|b| b.num_rows()).sum::<usize>(), 1);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        1
    );
}
