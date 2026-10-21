use std::io::{Cursor, Write};

use super::*;

fn open(bytes: &[u8]) -> Result<OrcInspection, String> {
    inspect(
        &mut Cursor::new(bytes),
        bytes.len() as u64,
        &OrcOpenBudget::default(),
        &mut || Ok(()),
    )
}

fn tail(bytes: &[u8]) -> (proto::Footer, proto::PostScript, usize) {
    let ps_len = usize::from(bytes[bytes.len() - 1]);
    let ps_offset = bytes.len() - 1 - ps_len;
    let ps = proto::PostScript::decode(&bytes[ps_offset..bytes.len() - 1]).unwrap();
    let footer_offset = ps_offset - ps.footer_length.unwrap() as usize;
    let footer = proto::Footer::decode(&bytes[footer_offset..ps_offset]).unwrap();
    (footer, ps, footer_offset)
}

fn edit_footer(bytes: &[u8], edit: impl FnOnce(&mut proto::Footer)) -> Vec<u8> {
    let (mut footer, mut ps, offset) = tail(bytes);
    edit(&mut footer);
    let footer = footer.encode_to_vec();
    let mut output = bytes[..offset].to_vec();
    ps.footer_length = Some(footer.len() as u64);
    output.extend(footer);
    let ps = ps.encode_to_vec();
    output.extend_from_slice(&ps);
    output.push(ps.len() as u8);
    output
}

fn edit_ps(bytes: &[u8], edit: impl FnOnce(&mut proto::PostScript)) -> Vec<u8> {
    let (_, mut ps, _) = tail(bytes);
    let offset = bytes.len() - 1 - usize::from(bytes[bytes.len() - 1]);
    edit(&mut ps);
    let ps = ps.encode_to_vec();
    let mut output = bytes[..offset].to_vec();
    output.extend_from_slice(&ps);
    output.push(ps.len() as u8);
    output
}

fn compressed_chunk(bytes: &[u8], kind: CompressionKind) -> Vec<u8> {
    let encoded = match kind {
        CompressionKind::Zlib => {
            let mut encoder =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
            encoder.write_all(bytes).unwrap();
            encoder.finish().unwrap()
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

fn compressed_fixture(kind: CompressionKind) -> Vec<u8> {
    let bytes = test_fixture_bytes().unwrap();
    let (mut footer, mut ps, _) = tail(&bytes);
    let mut output = b"ORC".to_vec();
    for stripe in &mut footer.stripes {
        let offset = stripe.offset.unwrap() as usize;
        let footer_offset = offset + stripe.data_length.unwrap() as usize;
        let old_footer =
            &bytes[footer_offset..footer_offset + stripe.footer_length.unwrap() as usize];
        let mut stripe_footer = proto::StripeFooter::decode(old_footer).unwrap();
        let data = compressed_chunk(&bytes[offset..footer_offset], kind);
        stripe_footer.streams[0].length = Some(data.len() as u64);
        let stripe_footer = compressed_chunk(&stripe_footer.encode_to_vec(), kind);
        stripe.offset = Some(output.len() as u64);
        stripe.data_length = Some(data.len() as u64);
        stripe.footer_length = Some(stripe_footer.len() as u64);
        output.extend(data);
        output.extend(stripe_footer);
    }
    footer.content_length = Some(output.len() as u64);
    let footer = compressed_chunk(&footer.encode_to_vec(), kind);
    ps.compression = Some(kind as i32);
    ps.footer_length = Some(footer.len() as u64);
    output.extend(footer);
    let ps = ps.encode_to_vec();
    output.extend_from_slice(&ps);
    output.push(ps.len() as u8);
    output
}

#[test]
fn deterministic_fixture_has_complete_schema_stripes_streams_and_read_account() {
    let bytes = test_fixture_bytes().unwrap();
    assert_eq!(bytes, test_fixture_bytes().unwrap());
    let result = open(&bytes).unwrap();
    assert_eq!(result.total_rows, 4);
    assert_eq!(result.schema.len(), 2);
    assert_eq!(result.schema[1].name, "id");
    assert_eq!(result.schema[1].path, "root.id");
    assert_eq!(result.schema[1].parent, Some(0));
    assert_eq!(result.schema[1].kind, "LONG");
    assert_eq!(result.stripes.len(), 2);
    assert_eq!(result.stripes[0].streams[0].offset, 3);
    assert_eq!(result.stripes[0].streams[0].length, 3);
    assert_eq!(&bytes[3..6], &[254, 2, 4]);
    // Exactly the six data bytes are skipped, every other source byte is read
    // once. The trailer length byte and magic are included in the account.
    assert_eq!(result.source_bytes, bytes.len() as u64 - 6);
    assert!(result.retained_bytes() > size_of::<OrcInspection>() as u64);
}

#[test]
fn manual_fixture_is_accepted_by_the_separate_legacy_row_reader_path() {
    // Trust is restricted to these fixed self-produced bytes. The published
    // reader is not used anywhere in the production metadata path.
    use arrow_array::{Array, Int64Array};
    let bytes = test_fixture_bytes().unwrap();
    let reader = orc_rust::ArrowReaderBuilder::try_new(bytes::Bytes::from(bytes))
        .unwrap()
        .build();
    let mut values = Vec::new();
    for batch in reader {
        let batch = batch.unwrap();
        let array = batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        assert_eq!(array.null_count(), 0);
        values.extend_from_slice(array.values());
    }
    assert_eq!(values, [1, 2, 3, 4]);
}

#[test]
fn malformed_header_postscript_and_extents_fail_without_panics() {
    let bytes = test_fixture_bytes().unwrap();
    for length in 0..bytes.len() {
        assert!(open(&bytes[..length]).is_err());
    }
    let mut wrong_header = bytes.clone();
    wrong_header[0] = b'X';
    assert!(open(&wrong_header).unwrap_err().contains("magic"));
    let invalid = edit_ps(&bytes, |ps| ps.footer_length = Some(u64::MAX));
    assert!(open(&invalid).unwrap_err().contains("length"));
    let invalid = edit_ps(&bytes, |ps| ps.metadata_length = Some(u64::MAX));
    assert!(open(&invalid).unwrap_err().contains("overlaps"));
    let invalid = edit_footer(&bytes, |footer| footer.stripes[0].offset = Some(u64::MAX));
    assert!(open(&invalid).unwrap_err().contains("outside"));
    let invalid = edit_footer(&bytes, |footer| footer.stripes[1].offset = Some(3));
    assert!(open(&invalid).unwrap_err().contains("overlap"));
}

#[test]
fn stripe_rows_stream_lengths_and_content_boundaries_are_coherent() {
    let bytes = test_fixture_bytes().unwrap();
    let invalid = edit_footer(&bytes, |footer| footer.number_of_rows = Some(5));
    assert!(open(&invalid).unwrap_err().contains("row counts"));
    let invalid = edit_footer(&bytes, |footer| footer.content_length = Some(3));
    assert!(open(&invalid).unwrap_err().contains("content length"));
    let invalid = edit_footer(&bytes, |footer| footer.stripes[0].data_length = Some(2));
    assert!(open(&invalid).is_err());
    let invalid = edit_footer(&bytes, |footer| footer.stripes[0].number_of_rows = None);
    assert!(open(&invalid).unwrap_err().contains("missing"));
}

#[test]
fn row_count_must_fit_exact_presentation_numbers() {
    // An empty Struct carries rows without data streams, so both boundaries
    // are valid ORC framing without allocating or reading row data.
    let empty_struct = |rows| {
        let stripe_footer = proto::StripeFooter {
            columns: vec![proto::ColumnEncoding {
                kind: Some(0),
                ..Default::default()
            }],
            ..Default::default()
        }
        .encode_to_vec();
        let mut bytes = b"ORC".to_vec();
        bytes.extend_from_slice(&stripe_footer);
        let footer = proto::Footer {
            header_length: Some(3),
            content_length: Some(bytes.len() as u64),
            stripes: vec![proto::StripeInformation {
                offset: Some(3),
                index_length: Some(0),
                data_length: Some(0),
                footer_length: Some(stripe_footer.len() as u64),
                number_of_rows: Some(rows),
                ..Default::default()
            }],
            types: vec![proto::Type {
                kind: Some(12),
                ..Default::default()
            }],
            number_of_rows: Some(rows),
            ..Default::default()
        }
        .encode_to_vec();
        let postscript = proto::PostScript {
            footer_length: Some(footer.len() as u64),
            compression: Some(0),
            compression_block_size: Some(256 * 1024),
            version: vec![0, 12],
            metadata_length: Some(0),
            magic: Some("ORC".into()),
            ..Default::default()
        }
        .encode_to_vec();
        bytes.extend(footer);
        bytes.extend_from_slice(&postscript);
        bytes.push(u8::try_from(postscript.len()).unwrap());
        bytes
    };
    let at_limit = open(&empty_struct(MAX_EXACT_ROW_COUNT)).unwrap();
    assert_eq!(at_limit.total_rows, MAX_EXACT_ROW_COUNT);
    assert_eq!(at_limit.stripes[0].rows, MAX_EXACT_ROW_COUNT);
    let above_limit = open(&empty_struct(MAX_EXACT_ROW_COUNT + 1)).unwrap_err();
    assert!(above_limit.contains("ORC file row count 9007199254740992"));
    assert!(above_limit.contains("exact presentation limit of 9007199254740991"));
}

#[test]
fn unknown_enums_encryption_and_versions_fail_explicitly() {
    let bytes = test_fixture_bytes().unwrap();
    for invalid in [
        edit_ps(&bytes, |ps| ps.compression = Some(200)),
        edit_ps(&bytes, |ps| ps.compression = Some(3)),
        edit_ps(&bytes, |ps| ps.version = vec![2, 0]),
        edit_footer(&bytes, |footer| {
            footer.encryption = Some(Default::default())
        }),
        edit_footer(&bytes, |footer| footer.types[1].kind = Some(999)),
    ] {
        assert!(open(&invalid).is_err());
    }
}

#[test]
fn source_decoded_retained_and_dimension_budgets_bind() {
    let bytes = test_fixture_bytes().unwrap();
    for budget in [
        OrcOpenBudget {
            max_source_bytes: 4,
            ..Default::default()
        },
        OrcOpenBudget {
            max_decoded_bytes: 10,
            ..Default::default()
        },
        OrcOpenBudget {
            max_retained_bytes: 10,
            ..Default::default()
        },
        OrcOpenBudget {
            max_stripes: 1,
            ..Default::default()
        },
        OrcOpenBudget {
            max_types: 1,
            ..Default::default()
        },
        OrcOpenBudget {
            max_streams: 1,
            ..Default::default()
        },
        OrcOpenBudget {
            max_depth: 1,
            ..Default::default()
        },
        OrcOpenBudget {
            max_string_bytes: 3,
            ..Default::default()
        },
    ] {
        assert!(
            inspect(
                &mut Cursor::new(&bytes),
                bytes.len() as u64,
                &budget,
                &mut || Ok(())
            )
            .is_err()
        );
    }
}

#[test]
fn source_and_retained_budgets_accept_exact_and_refuse_one_smaller() {
    let bytes = test_fixture_bytes().unwrap();
    let result = open(&bytes).unwrap();
    let budget = OrcOpenBudget {
        max_source_bytes: result.source_bytes,
        max_retained_bytes: result.retained_bytes(),
        ..Default::default()
    };
    inspect(
        &mut Cursor::new(&bytes),
        bytes.len() as u64,
        &budget,
        &mut || Ok(()),
    )
    .unwrap();
    for budget in [
        OrcOpenBudget {
            max_source_bytes: result.source_bytes - 1,
            ..Default::default()
        },
        OrcOpenBudget {
            max_retained_bytes: result.retained_bytes() - 1,
            ..Default::default()
        },
    ] {
        assert!(
            inspect(
                &mut Cursor::new(&bytes),
                bytes.len() as u64,
                &budget,
                &mut || Ok(())
            )
            .is_err()
        );
    }
}

#[test]
fn cumulative_protobuf_admission_includes_postscript_and_every_stripe_footer() {
    let bytes = test_fixture_bytes().unwrap();
    let (footer, _, footer_offset) = tail(&bytes);
    let ps_offset = bytes.len() - 1 - usize::from(bytes[bytes.len() - 1]);
    let default = OrcOpenBudget::default();
    let mut total = wire::validate(
        &bytes[ps_offset..bytes.len() - 1],
        wire::Kind::PostScript,
        &default,
        &mut || Ok(()),
    )
    .unwrap()
        + wire::validate(
            &bytes[footer_offset..ps_offset],
            wire::Kind::Footer,
            &default,
            &mut || Ok(()),
        )
        .unwrap();
    for stripe in footer.stripes {
        let offset = (stripe.offset.unwrap()
            + stripe.index_length.unwrap()
            + stripe.data_length.unwrap()) as usize;
        let end = offset + stripe.footer_length.unwrap() as usize;
        total += wire::validate(
            &bytes[offset..end],
            wire::Kind::StripeFooter,
            &default,
            &mut || Ok(()),
        )
        .unwrap();
    }
    let budget = OrcOpenBudget {
        max_decoded_bytes: total,
        ..Default::default()
    };
    inspect(
        &mut Cursor::new(&bytes),
        bytes.len() as u64,
        &budget,
        &mut || Ok(()),
    )
    .unwrap();
    let budget = OrcOpenBudget {
        max_decoded_bytes: total - 1,
        ..Default::default()
    };
    assert!(
        inspect(
            &mut Cursor::new(&bytes),
            bytes.len() as u64,
            &budget,
            &mut || Ok(())
        )
        .unwrap_err()
        .contains("allocation")
    );
}

#[test]
fn cancellation_propagates_at_every_checkpoint_without_publication() {
    let bytes = test_fixture_bytes().unwrap();
    let mut calls = 0;
    inspect(
        &mut Cursor::new(&bytes),
        bytes.len() as u64,
        &OrcOpenBudget::default(),
        &mut || {
            calls += 1;
            Ok(())
        },
    )
    .unwrap();
    for fail_at in 1..=calls {
        let mut step = 0;
        let failure = inspect(
            &mut Cursor::new(&bytes),
            bytes.len() as u64,
            &OrcOpenBudget::default(),
            &mut || {
                step += 1;
                if step == fail_at {
                    Err("test canceled".into())
                } else {
                    Ok(())
                }
            },
        )
        .unwrap_err();
        assert_eq!(failure, "test canceled");
    }
}

#[test]
fn schema_rejects_cycles_shared_children_unreachable_and_bad_arity() {
    let bytes = test_fixture_bytes().unwrap();
    for invalid in [
        edit_footer(&bytes, |footer| footer.types[0].subtypes[0] = 0),
        edit_footer(&bytes, |footer| footer.types[0].subtypes.push(1)),
        edit_footer(&bytes, |footer| footer.types[0].subtypes[0] = 999),
        edit_footer(&bytes, |footer| footer.types[0].field_names.clear()),
        edit_footer(&bytes, |footer| {
            footer.types.push(proto::Type {
                kind: Some(4),
                ..Default::default()
            })
        }),
        edit_footer(&bytes, |footer| {
            footer.types[1].kind = Some(10);
            footer.types[1].subtypes = vec![1];
        }),
    ] {
        assert!(open(&invalid).is_err());
    }
}

#[test]
fn nested_struct_list_map_union_decimal_char_schema_retains_native_shape() {
    let types = vec![
        proto::Type {
            kind: Some(12),
            subtypes: vec![1, 3, 6],
            field_names: vec!["items".into(), "mapping".into(), "choice".into()],
            ..Default::default()
        },
        proto::Type {
            kind: Some(10),
            subtypes: vec![2],
            ..Default::default()
        },
        proto::Type {
            kind: Some(14),
            precision: Some(20),
            scale: Some(2),
            ..Default::default()
        },
        proto::Type {
            kind: Some(11),
            subtypes: vec![4, 5],
            ..Default::default()
        },
        proto::Type {
            kind: Some(7),
            ..Default::default()
        },
        proto::Type {
            kind: Some(17),
            maximum_length: Some(8),
            ..Default::default()
        },
        proto::Type {
            kind: Some(13),
            subtypes: vec![7, 8],
            ..Default::default()
        },
        proto::Type {
            kind: Some(4),
            ..Default::default()
        },
        proto::Type {
            kind: Some(9),
            ..Default::default()
        },
    ];
    let fields = schema(&types, &OrcOpenBudget::default(), &mut || Ok(())).unwrap();
    assert_eq!(fields[2].path, "root.items.element");
    assert_eq!(fields[2].kind, "DECIMAL(20,2)");
    assert_eq!(fields[5].path, "root.mapping.value");
    assert_eq!(fields[5].kind, "CHAR(8)");
    assert_eq!(fields[8].path, "root.choice.member1");
}

#[test]
fn preflight_rejects_bad_lengths_wire_types_utf8_duplicates_and_packed_floods() {
    let budget = OrcOpenBudget::default();
    for bytes in [
        vec![0x22, 0xff, 0xff, 0xff, 0xff, 0x0f], // oversized Type payload
        vec![0x22, 2, 0x1a, 0xff],                // field-name length missing
        vec![0x22, 3, 0x1a, 1, 0xff],             // invalid UTF-8
        vec![0x08, 3, 0x08, 3],                   // duplicate header length
        vec![0x0a, 0],                            // wrong header length wire type
        vec![0x03],                               // forbidden group
        vec![0x00],                               // field zero
    ] {
        assert!(wire::validate(&bytes, wire::Kind::Footer, &budget, &mut || Ok(())).is_err());
    }
    let packed = proto::Type {
        kind: Some(12),
        subtypes: vec![1; budget.max_types + 1],
        ..Default::default()
    }
    .encode_to_vec();
    assert!(wire::validate(&packed, wire::Kind::Type, &budget, &mut || Ok(())).is_err());
    // Unknown length-delimited binary does not become a String or nested
    // message, and is safely skipped without scanning its payload as protobuf.
    assert!(
        wire::validate(
            &[0x7a, 2, 0xff, 0xff],
            wire::Kind::Footer,
            &budget,
            &mut || Ok(())
        )
        .is_ok()
    );
}

#[test]
fn protobuf_empty_message_flood_is_admitted_before_materialization() {
    let budget = OrcOpenBudget {
        max_decoded_bytes: 1024,
        ..Default::default()
    };
    let footer = [0x1a, 0, 0x1a, 0];
    assert!(
        wire::validate(&footer, wire::Kind::Footer, &budget, &mut || Ok(()))
            .unwrap_err()
            .contains("allocation")
    );
}

#[test]
fn every_metadata_codec_has_exact_and_one_smaller_output_bounds() {
    let bytes = b"ORC metadata needs bounds; ORC metadata needs bounds";
    for kind in [
        CompressionKind::Zlib,
        CompressionKind::Snappy,
        CompressionKind::Lz4,
        CompressionKind::Zstd,
    ] {
        let chunk = compressed_chunk(bytes, kind);
        assert_eq!(
            compression::decode(&chunk, kind, 256 * 1024, bytes.len() as u64, &mut || Ok(()))
                .unwrap(),
            bytes
        );
        assert!(
            compression::decode(
                &chunk,
                kind,
                256 * 1024,
                bytes.len() as u64 - 1,
                &mut || Ok(())
            )
            .is_err()
        );
        assert_eq!(open(&compressed_fixture(kind)).unwrap().total_rows, 4);
    }
}

#[test]
fn compressed_chunk_framing_cannot_exceed_stored_or_decoded_ranges() {
    let original = [7, 0, 0, 1, 2, 3];
    assert_eq!(
        compression::decode(&original, CompressionKind::Zlib, 3, 3, &mut || Ok(())).unwrap(),
        [1, 2, 3]
    );
    for bytes in [
        &[0][..],
        &[0, 0, 0][..],
        &[7, 0, 0, 1][..],
        &[9, 0, 0, 1, 2, 3, 4][..],
    ] {
        assert!(compression::decode(bytes, CompressionKind::Zlib, 3, 3, &mut || Ok(())).is_err());
    }
    let chunk = compressed_chunk(&vec![0; 65_536], CompressionKind::Zlib);
    assert!(
        compression::decode(&chunk, CompressionKind::Zlib, 256 * 1024, 100, &mut || Ok(
            ()
        ))
        .unwrap_err()
        .contains("exceeds")
    );
}

#[test]
fn stream_types_columns_region_order_and_duplicates_are_checked() {
    let stream = |kind, column, length| proto::Stream {
        kind: Some(kind),
        column: Some(column),
        length: Some(length),
    };
    let check = |entries: Vec<proto::Stream>| streams(&entries, 3, 5, 9, 2, &mut || Ok(()));
    assert!(check(vec![stream(6, 1, 2), stream(1, 1, 4)]).is_ok());
    for entries in [
        vec![stream(1, 1, 6)],
        vec![stream(6, 1, 3), stream(1, 1, 3)],
        vec![stream(6, 1, 2), stream(1, 2, 4)],
        vec![stream(6, 1, 2), stream(1, 1, 2), stream(1, 1, 2)],
        vec![stream(99, 1, 6)],
        vec![stream(6, 1, 2), stream(9, 1, 4)],
    ] {
        assert!(check(entries).is_err());
    }
}

#[test]
fn invalid_settings_never_reach_source_io() {
    let mut calls = 0;
    let result = inspect(
        &mut Cursor::new([]),
        0,
        &OrcOpenBudget {
            max_depth: 65,
            ..Default::default()
        },
        &mut || {
            calls += 1;
            Ok(())
        },
    );
    assert!(result.is_err());
    assert_eq!(calls, 0);
}

#[test]
fn short_source_reads_preserve_exact_byte_account_and_complete_inventory() {
    struct Fragmented(Cursor<Vec<u8>>);
    impl Read for Fragmented {
        fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
            let end = output.len().min(2);
            self.0.read(&mut output[..end])
        }
    }
    impl Seek for Fragmented {
        fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
            self.0.seek(position)
        }
    }
    let bytes = test_fixture_bytes().unwrap();
    let expected = open(&bytes).unwrap();
    let fragmented = inspect(
        &mut Fragmented(Cursor::new(bytes.clone())),
        bytes.len() as u64,
        &OrcOpenBudget::default(),
        &mut || Ok(()),
    )
    .unwrap();
    assert_eq!(fragmented, expected);
}

#[test]
fn deflate_requires_its_terminal_marker_and_refuses_trailing_input() {
    let bytes = b"bounded metadata payload";
    let chunk = compressed_chunk(bytes, CompressionKind::Zlib);
    let payload = &chunk[3..];
    for end in 0..payload.len() {
        let mut wrapped = ((end as u32) << 1).to_le_bytes()[..3].to_vec();
        wrapped.extend_from_slice(&payload[..end]);
        assert!(
            compression::decode(&wrapped, CompressionKind::Zlib, 256 * 1024, 64, &mut || Ok(
                ()
            ))
            .is_err()
        );
    }
    let mut wrapped = (((payload.len() + 1) as u32) << 1).to_le_bytes()[..3].to_vec();
    wrapped.extend_from_slice(payload);
    wrapped.push(0);
    assert!(
        compression::decode(&wrapped, CompressionKind::Zlib, 256 * 1024, 64, &mut || Ok(
            ()
        ))
        .is_err()
    );
}

#[test]
fn checked_capture_caches_exact_metadata_and_schema_for_fresh_bounded_scans() {
    use arrow_array::Int64Array;
    let bytes = test_fixture_bytes().unwrap();
    let capture = inspect_for_rows(
        &mut Cursor::new(&bytes),
        bytes.len() as u64,
        &OrcOpenBudget::default(),
        &mut || Ok(()),
    )
    .unwrap();
    assert_eq!(capture.inspection.source_bytes, bytes.len() as u64 - 6);
    let binding = capture.binding.as_ref().unwrap();
    let schema = binding.schema();
    assert!(std::sync::Arc::ptr_eq(&schema, &binding.schema()));
    assert!(binding.working_bytes_upper_bound().unwrap() < 64 * 1024 * 1024);
    assert!(capture.retained_bytes() > capture.inspection.retained_bytes());
    for _ in 0..2 {
        let reader = binding
            .reader(
                bytes::Bytes::from(bytes.clone()),
                2,
                std::sync::Arc::new(|| Ok(())),
            )
            .unwrap();
        let mut values = Vec::new();
        for batch in reader {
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
        assert_eq!(values, [1, 2, 3, 4]);
    }
}

#[test]
fn measured_tail_proof_survives_missing_content_length_and_unknown_postscript_fields() {
    let bytes = test_fixture_bytes().unwrap();
    let missing = edit_footer(&bytes, |footer| footer.content_length = None);
    let (_, ps, _) = tail(&bytes);
    let old_length = *bytes.last().unwrap();
    let mut unknown = bytes[..bytes.len() - 1].to_vec();
    unknown.extend([0xf8, 1, 1]);
    unknown.push(old_length + 3);
    for bytes in [missing, unknown] {
        let capture = inspect_for_rows(
            &mut Cursor::new(&bytes),
            bytes.len() as u64,
            &OrcOpenBudget::default(),
            &mut || Ok(()),
        )
        .unwrap();
        let reader = capture
            .binding
            .unwrap()
            .reader(bytes::Bytes::from(bytes), 2, std::sync::Arc::new(|| Ok(())))
            .unwrap();
        assert_eq!(
            reader.map(|batch| batch.unwrap().num_rows()).sum::<usize>(),
            4
        );
    }
    assert_eq!(ps.version, [0, 12]);
}

#[test]
fn combined_row_capture_retention_has_exact_and_one_smaller_admission() {
    let bytes = test_fixture_bytes().unwrap();
    let capture = inspect_for_rows(
        &mut Cursor::new(&bytes),
        bytes.len() as u64,
        &OrcOpenBudget::default(),
        &mut || Ok(()),
    )
    .unwrap();
    let retained = capture.retained_bytes();
    let exact = OrcOpenBudget {
        max_retained_bytes: retained,
        ..Default::default()
    };
    inspect_for_rows(
        &mut Cursor::new(&bytes),
        bytes.len() as u64,
        &exact,
        &mut || Ok(()),
    )
    .unwrap();
    let smaller = OrcOpenBudget {
        max_retained_bytes: retained - 1,
        ..Default::default()
    };
    assert!(
        inspect_for_rows(
            &mut Cursor::new(&bytes),
            bytes.len() as u64,
            &smaller,
            &mut || Ok(())
        )
        .unwrap_err()
        .contains("retained")
    );
}

#[test]
fn every_admitted_compressed_capture_can_bind_and_stream_real_rows() {
    for codec in [
        CompressionKind::Zlib,
        CompressionKind::Snappy,
        CompressionKind::Lz4,
        CompressionKind::Zstd,
    ] {
        let bytes = compressed_fixture(codec);
        let capture = inspect_for_rows(
            &mut Cursor::new(&bytes),
            bytes.len() as u64,
            &OrcOpenBudget::default(),
            &mut || Ok(()),
        )
        .unwrap();
        let binding = capture.binding.unwrap();
        assert!(binding.working_bytes_upper_bound().unwrap() < 64 * 1024 * 1024);
        let reader = binding
            .reader(bytes::Bytes::from(bytes), 1, std::sync::Arc::new(|| Ok(())))
            .unwrap();
        assert_eq!(
            reader.map(|batch| batch.unwrap().num_rows()).sum::<usize>(),
            4
        );
    }
}

#[test]
fn row_binding_refusal_preserves_the_metadata_inspection() {
    let bytes = test_fixture_bytes().unwrap();
    // A dictionary encoding on a non-string column is observable metadata,
    // but no row decoder may interpret it as valid integer encoding.
    let (mut footer, mut ps, offset) = tail(&bytes);
    let info = &mut footer.stripes[0];
    let start = (info.offset.unwrap() + info.data_length.unwrap()) as usize;
    let end = start + info.footer_length.unwrap() as usize;
    let mut stripe = proto::StripeFooter::decode(&bytes[start..end]).unwrap();
    stripe.columns[1].kind = Some(1);
    let changed = stripe.encode_to_vec();
    assert_eq!(changed.len(), end - start);
    let mut changed_bytes = bytes.clone();
    changed_bytes[start..end].copy_from_slice(&changed);
    let footer_bytes = footer.encode_to_vec();
    ps.footer_length = Some(footer_bytes.len() as u64);
    let ps_bytes = ps.encode_to_vec();
    changed_bytes.truncate(offset);
    changed_bytes.extend(footer_bytes);
    changed_bytes.extend_from_slice(&ps_bytes);
    changed_bytes.push(ps_bytes.len() as u8);
    let capture = inspect_for_rows(
        &mut Cursor::new(&changed_bytes),
        changed_bytes.len() as u64,
        &OrcOpenBudget::default(),
        &mut || Ok(()),
    )
    .unwrap();
    assert_eq!(capture.inspection.total_rows, 4);
    assert!(capture.binding.unwrap_err().contains("dictionary"));
}

#[test]
fn richer_disposable_fixture_has_real_union_nullable_nested_and_unicode_values() {
    use arrow_array::{Array, Int64Array, ListArray, StringArray, StructArray, UnionArray};
    let bytes = test_rich_fixture_bytes().unwrap();
    assert_eq!(bytes, test_rich_fixture_bytes().unwrap());
    assert!(bytes.len() < 16 * 1024);
    let capture = inspect_for_rows(
        &mut Cursor::new(&bytes),
        bytes.len() as u64,
        &OrcOpenBudget::default(),
        &mut || Ok(()),
    )
    .unwrap();
    assert_eq!(capture.inspection.total_rows, 3);
    assert_eq!(capture.inspection.stripes.len(), 2);
    let reader = capture
        .binding
        .unwrap()
        .reader(bytes::Bytes::from(bytes), 2, std::sync::Arc::new(|| Ok(())))
        .unwrap();
    let batches = reader.collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(
        batches.iter().map(|batch| batch.num_rows()).sum::<usize>(),
        3
    );
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .values(),
        &[1, 2]
    );
    let label = batches[0]
        .column(1)
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap();
    assert_eq!(label.value(0), "alpha");
    assert!(label.is_null(1));
    let choice = batches[0]
        .column(2)
        .as_any()
        .downcast_ref::<UnionArray>()
        .unwrap();
    assert_eq!(choice.type_ids().as_ref(), &[0, 1]);
    assert_eq!(
        choice
            .child(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        10
    );
    assert_eq!(
        choice
            .child(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap()
            .value(1),
        "twenty"
    );
    let tags = batches[0]
        .column(3)
        .as_any()
        .downcast_ref::<ListArray>()
        .unwrap();
    assert_eq!((tags.value_length(0), tags.value_length(1)), (2, 0));
    let details = batches[0]
        .column(4)
        .as_any()
        .downcast_ref::<StructArray>()
        .unwrap();
    assert_eq!(
        details
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        100
    );
    assert!(details.is_null(1));
    assert_eq!(
        batches[1]
            .column(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap()
            .value(0),
        "猫"
    );
    assert_eq!(
        batches[1]
            .column(4)
            .as_any()
            .downcast_ref::<StructArray>()
            .unwrap()
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        300
    );
}
