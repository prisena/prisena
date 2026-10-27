use std::sync::Arc;

use parquet::basic::{Compression, Repetition};
use parquet::schema::types::{ColumnDescriptor, ColumnPath, Type as SchemaType};
use polars_parquet_format::thrift::protocol::TCompactOutputProtocol;
use polars_parquet_format::{
    DataPageHeader, DataPageHeaderV2, DictionaryPageHeader, Encoding as WireEncoding,
};

use super::*;

#[derive(Default)]
struct Control {
    checks: usize,
    stop: Option<usize>,
}
impl PhysicalControl for Control {
    type Error = &'static str;
    type Permit = ();
    fn checkpoint(&mut self) -> std::result::Result<(), Self::Error> {
        self.checks += 1;
        if self.stop == Some(self.checks) {
            Err("original-cancel")
        } else {
            Ok(())
        }
    }
    fn reserve(&mut self, _: u64) -> std::result::Result<(), Self::Error> {
        Ok(())
    }
}
fn data_header(values: i32, encoding: WireEncoding, body_len: usize) -> PageHeader {
    PageHeader::new(
        PageType::DATA_PAGE,
        body_len as i32,
        body_len as i32,
        None,
        DataPageHeader::new(
            values,
            encoding,
            WireEncoding::RLE,
            WireEncoding::BIT_PACKED,
            None,
        ),
        None,
        None,
        None,
    )
}
fn encode(header: &PageHeader, body: &[u8]) -> (Vec<u8>, usize) {
    let mut bytes = Vec::new();
    header
        .write_to_out_protocol(&mut TCompactOutputProtocol::new(&mut bytes))
        .unwrap();
    let decoded = bytes.len() + header.uncompressed_page_size as usize;
    bytes.extend_from_slice(body);
    (bytes, decoded)
}
fn chunk(
    kind: Type,
    rep: i16,
    def: i16,
    pages: &[(PageHeader, Vec<u8>)],
    values: i64,
    compression: Compression,
) -> (Vec<u8>, ColumnChunkMetaData) {
    let primitive = Arc::new(
        SchemaType::primitive_type_builder("x", kind)
            .with_repetition(if def > 0 {
                Repetition::OPTIONAL
            } else {
                Repetition::REQUIRED
            })
            .build()
            .unwrap(),
    );
    let descr = Arc::new(ColumnDescriptor::new(
        primitive,
        def,
        rep,
        ColumnPath::new(vec!["x".into()]),
    ));
    let mut source = b"PAR1".to_vec();
    let mut decoded = 0usize;
    let mut data = 4;
    let mut dictionary = None;
    let mut data_seen = false;
    for (header, body) in pages {
        if header.type_ == PageType::DICTIONARY_PAGE {
            dictionary = Some(source.len() as i64);
        } else if !data_seen {
            data = source.len() as i64;
            data_seen = true;
        }
        let (bytes, n) = encode(header, body);
        source.extend(bytes);
        decoded += n;
    }
    let metadata = ColumnChunkMetaData::builder(descr)
        .set_num_values(values)
        .set_compression(compression)
        .set_data_page_offset(data)
        .set_dictionary_page_offset(dictionary)
        .set_total_compressed_size((source.len() - 4) as i64)
        .set_total_uncompressed_size(decoded as i64)
        .build()
        .unwrap();
    (source, metadata)
}
#[test]
fn plain_pages_preserve_actual_values_unused_bitpacked_tag_and_exact_limits() {
    let header = data_header(2, WireEncoding::PLAIN, 8);
    let body = [1i32.to_le_bytes(), 2i32.to_le_bytes()].concat();
    let (source, metadata) = chunk(
        Type::INT32,
        0,
        0,
        &[(header, body.clone())],
        2,
        Compression::UNCOMPRESSED,
    );
    let limits = PhysicalLimits {
        max_pages: 1,
        max_page_bytes: 8,
        ..PhysicalLimits::default()
    };
    let checked = scan_column(&source, &metadata, false, &limits, &mut Control::default()).unwrap();
    assert_eq!(checked.pages[0].page.buffer().as_ref(), body);
    assert_eq!(checked.levels, [Level { rep: 0, def: 0 }; 2]);
    assert_eq!(checked.num_rows, 2);
    assert!(checked.owned_bytes >= 8 + 8);
    for smaller in [
        PhysicalLimits {
            max_pages: 0,
            ..limits
        },
        PhysicalLimits {
            max_page_bytes: 7,
            ..limits
        },
        PhysicalLimits {
            max_column_values: 1,
            ..limits
        },
    ] {
        assert!(scan_column(&source, &metadata, false, &smaller, &mut Control::default()).is_err());
    }
}
#[test]
fn crc_extents_declared_totals_and_v2_lengths_are_checked() {
    let mut header = data_header(1, WireEncoding::PLAIN, 4);
    header.crc = Some(crc32fast::hash(&[1, 2, 3, 4]) as i32);
    let (mut source, metadata) = chunk(
        Type::INT32,
        0,
        0,
        &[(header, vec![1, 2, 3, 4])],
        1,
        Compression::UNCOMPRESSED,
    );
    scan_column(
        &source,
        &metadata,
        false,
        &PhysicalLimits::default(),
        &mut Control::default(),
    )
    .unwrap();
    *source.last_mut().unwrap() ^= 1;
    assert!(matches!(
        scan_column(
            &source,
            &metadata,
            false,
            &PhysicalLimits::default(),
            &mut Control::default()
        ),
        Err(PhysicalError::Invalid("page-crc"))
    ));
    let v2 = PageHeader::new(
        PageType::DATA_PAGE_V2,
        4,
        4,
        None,
        None,
        None,
        None,
        DataPageHeaderV2::new(1, 0, 1, WireEncoding::PLAIN, 4, 4, false, None),
    );
    let (source, metadata) = chunk(
        Type::INT32,
        0,
        0,
        &[(v2, vec![0; 4])],
        1,
        Compression::UNCOMPRESSED,
    );
    assert!(
        scan_column(
            &source,
            &metadata,
            false,
            &PhysicalLimits::default(),
            &mut Control::default()
        )
        .is_err()
    );
    let (source, metadata) = chunk(
        Type::INT32,
        0,
        0,
        &[(data_header(1, WireEncoding::PLAIN, 3), vec![0; 3])],
        1,
        Compression::UNCOMPRESSED,
    );
    assert!(
        scan_column(
            &source,
            &metadata,
            false,
            &PhysicalLimits::default(),
            &mut Control::default()
        )
        .is_err()
    );
}
#[test]
fn snappy_requires_actual_exact_output_and_unsupported_codec_never_runs() {
    let body = [1i32.to_le_bytes(), 2i32.to_le_bytes()].concat();
    let compressed = snap::raw::Encoder::new().compress_vec(&body).unwrap();
    let mut header = data_header(2, WireEncoding::PLAIN, body.len());
    header.compressed_page_size = compressed.len() as i32;
    let (source, metadata) = chunk(
        Type::INT32,
        0,
        0,
        &[(header.clone(), compressed.clone())],
        2,
        Compression::SNAPPY,
    );
    let checked = scan_column(
        &source,
        &metadata,
        false,
        &PhysicalLimits::default(),
        &mut Control::default(),
    )
    .unwrap();
    assert_eq!(checked.pages[0].page.buffer().as_ref(), body);
    header.uncompressed_page_size += 1;
    let (source, metadata) = chunk(
        Type::INT32,
        0,
        0,
        &[(header, compressed)],
        2,
        Compression::SNAPPY,
    );
    assert!(matches!(
        scan_column(
            &source,
            &metadata,
            false,
            &PhysicalLimits::default(),
            &mut Control::default()
        ),
        Err(PhysicalError::Invalid("snappy-output-size"))
    ));
    let (source, metadata) = chunk(
        Type::INT32,
        0,
        0,
        &[(data_header(1, WireEncoding::PLAIN, 4), vec![0; 4])],
        1,
        Compression::GZIP(Default::default()),
    );
    assert!(matches!(
        scan_column(
            &source,
            &metadata,
            false,
            &PhysicalLimits::default(),
            &mut Control::default()
        ),
        Err(PhysicalError::Unsupported("compression"))
    ));
}
#[test]
fn dictionary_before_reference_and_expanded_bytes_are_exact() {
    let dict_body = [1i32.to_le_bytes().as_slice(), b"x"].concat();
    let dict = PageHeader::new(
        PageType::DICTIONARY_PAGE,
        5,
        5,
        None,
        None,
        None,
        DictionaryPageHeader::new(1, WireEncoding::PLAIN_DICTIONARY, false),
        None,
    );
    let data = data_header(3, WireEncoding::RLE_DICTIONARY, 2);
    let (source, metadata) = chunk(
        Type::BYTE_ARRAY,
        0,
        0,
        &[(dict, dict_body), (data, vec![0, 6])],
        3,
        Compression::UNCOMPRESSED,
    );
    let limits = PhysicalLimits {
        max_expanded_binary_bytes: 3,
        ..PhysicalLimits::default()
    };
    let checked = scan_column(&source, &metadata, true, &limits, &mut Control::default()).unwrap();
    assert_eq!(checked.expanded_binary_bytes, 3);
    assert_eq!(checked.dictionary_bytes, 5);
    assert_eq!(checked.dictionary_values, 1);
    assert!(
        scan_column(
            &source,
            &metadata,
            true,
            &PhysicalLimits {
                max_expanded_binary_bytes: 2,
                ..limits
            },
            &mut Control::default()
        )
        .is_err()
    );
    let (source, metadata) = chunk(
        Type::BYTE_ARRAY,
        0,
        0,
        &[(data_header(1, WireEncoding::RLE_DICTIONARY, 2), vec![0, 2])],
        1,
        Compression::UNCOMPRESSED,
    );
    assert!(matches!(
        scan_column(&source, &metadata, true, &limits, &mut Control::default()),
        Err(PhysicalError::Invalid("dictionary-before-reference"))
    ));
}
#[test]
fn cancellation_propagates_without_a_completed_column() {
    let (source, metadata) = chunk(
        Type::INT32,
        0,
        0,
        &[(data_header(1, WireEncoding::PLAIN, 4), vec![0; 4])],
        1,
        Compression::UNCOMPRESSED,
    );
    let baseline = scan_column(
        &source,
        &metadata,
        false,
        &PhysicalLimits::default(),
        &mut Control::default(),
    )
    .unwrap();
    assert!(baseline.work_steps > 0);
    let mut complete = Control::default();
    scan_column(
        &source,
        &metadata,
        false,
        &PhysicalLimits::default(),
        &mut complete,
    )
    .unwrap();
    for stop in 1..=complete.checks {
        assert!(matches!(
            scan_column(
                &source,
                &metadata,
                false,
                &PhysicalLimits::default(),
                &mut Control {
                    stop: Some(stop),
                    ..Control::default()
                }
            ),
            Err(PhysicalError::Interrupted("original-cancel"))
        ));
    }
}

#[test]
fn v2_boolean_rle_value_stream_is_checked_before_handoff() {
    let body = vec![2, 0, 0, 0, 8, 1];
    let header = PageHeader::new(
        PageType::DATA_PAGE_V2,
        6,
        6,
        None,
        None,
        None,
        None,
        DataPageHeaderV2::new(4, 0, 4, WireEncoding::RLE, 0, 0, false, None),
    );
    let (source, metadata) = chunk(
        Type::BOOLEAN,
        0,
        0,
        &[(header, body.clone())],
        4,
        Compression::UNCOMPRESSED,
    );
    let checked = scan_column(
        &source,
        &metadata,
        false,
        &PhysicalLimits::default(),
        &mut Control::default(),
    )
    .unwrap();
    assert_eq!(checked.num_rows, 4);
    assert_eq!(checked.pages[0].page.buffer().as_ref(), body);
}

#[test]
fn an_undeclared_initial_dictionary_uses_only_its_exact_observed_end_for_data() {
    let dict = PageHeader::new(
        PageType::DICTIONARY_PAGE,
        4,
        4,
        None,
        None,
        None,
        DictionaryPageHeader::new(1, WireEncoding::PLAIN_DICTIONARY, false),
        None,
    );
    let dict_body = 42i32.to_le_bytes().to_vec();
    let (dict_encoded, _) = encode(&dict, &dict_body);
    let actual_data = 4 + dict_encoded.len();
    let data = data_header(1, WireEncoding::PLAIN_DICTIONARY, 2);
    let (source, explicit) = chunk(
        Type::INT32,
        0,
        0,
        &[(dict, dict_body), (data, vec![0, 2])],
        1,
        Compression::UNCOMPRESSED,
    );
    assert_eq!(explicit.data_page_offset(), actual_data as i64);
    let implicit = explicit
        .clone()
        .into_builder()
        .set_dictionary_page_offset(None)
        .set_data_page_offset(4)
        .build()
        .unwrap();
    let checked = scan_column(
        &source,
        &implicit,
        false,
        &PhysicalLimits::default(),
        &mut Control::default(),
    )
    .unwrap();
    assert_eq!(checked.pages.len(), 2);
    assert!(checked.pages[0].page.is_dictionary_page());
    assert!(checked.pages[1].page.is_data_page());
    assert_eq!(checked.num_rows, 1);
    // A declared dictionary never permits a data offset different from the
    // actual next header. The compatibility case does not create a seek/skip.
    let bad = explicit
        .clone()
        .into_builder()
        .set_data_page_offset(actual_data as i64 + 1)
        .build()
        .unwrap();
    assert!(matches!(
        scan_column(
            &source,
            &bad,
            false,
            &PhysicalLimits::default(),
            &mut Control::default()
        ),
        Err(PhysicalError::Invalid("data-offset"))
    ));
    // An absent dictionary cannot turn a data offset into a search range.
    let bad = implicit
        .into_builder()
        .set_data_page_offset(5)
        .set_total_compressed_size((source.len() - 5) as i64)
        .build()
        .unwrap();
    assert!(
        scan_column(
            &source,
            &bad,
            false,
            &PhysicalLimits::default(),
            &mut Control::default()
        )
        .is_err()
    );
}

#[test]
fn decoded_budget_counts_the_single_page_header_at_exact_and_one_smaller() {
    let header = data_header(1, WireEncoding::PLAIN, 4);
    let (encoded, _) = encode(&header, &[0; 4]);
    let header_bytes = encoded.len() - 4;
    let (source, metadata) = chunk(
        Type::INT32,
        0,
        0,
        &[(header, vec![0; 4])],
        1,
        Compression::UNCOMPRESSED,
    );
    let exact = metadata.uncompressed_size() as usize;
    assert_eq!(exact, header_bytes + 4);
    let limits = PhysicalLimits {
        max_decoded_bytes: exact,
        ..PhysicalLimits::default()
    };
    let checked = scan_column(&source, &metadata, false, &limits, &mut Control::default()).unwrap();
    assert_eq!(checked.decoded_bytes, exact as u64);
    for cap in [exact - 1, header_bytes - 1] {
        assert!(matches!(
            scan_column(
                &source,
                &metadata,
                false,
                &PhysicalLimits {
                    max_decoded_bytes: cap,
                    ..limits
                },
                &mut Control::default()
            ),
            Err(PhysicalError::Limit("decoded-bytes"))
        ));
    }
}

#[test]
fn decoded_budget_counts_dictionary_and_every_following_data_page_header() {
    let dictionary = PageHeader::new(
        PageType::DICTIONARY_PAGE,
        4,
        4,
        None,
        None,
        None,
        DictionaryPageHeader::new(1, WireEncoding::PLAIN, false),
        None,
    );
    let first = data_header(2, WireEncoding::RLE_DICTIONARY, 2);
    let second = data_header(1, WireEncoding::RLE_DICTIONARY, 2);
    let bodies = [
        (dictionary, 42i32.to_le_bytes().to_vec()),
        (first, vec![0, 4]),
        (second, vec![0, 2]),
    ];
    let expected = bodies.iter().map(|(h, b)| encode(h, b).1).sum::<usize>();
    let (source, metadata) = chunk(Type::INT32, 0, 0, &bodies, 3, Compression::UNCOMPRESSED);
    assert_eq!(metadata.uncompressed_size() as usize, expected);
    let limits = PhysicalLimits {
        max_decoded_bytes: expected,
        ..PhysicalLimits::default()
    };
    let checked = scan_column(&source, &metadata, false, &limits, &mut Control::default()).unwrap();
    assert_eq!(checked.pages.len(), 3);
    assert_eq!(checked.decoded_bytes, expected as u64);
    assert!(expected > 8); // 8 payload bytes; the rest is all three actual headers.
    assert!(matches!(
        scan_column(
            &source,
            &metadata,
            false,
            &PhysicalLimits {
                max_decoded_bytes: expected - 1,
                ..limits
            },
            &mut Control::default()
        ),
        Err(PhysicalError::Limit("decoded-bytes"))
    ));
}

fn assert_same_column(left: &CheckedColumn, right: &CheckedColumn) {
    assert_eq!(left.levels, right.levels);
    assert_eq!(left.num_rows, right.num_rows);
    assert_eq!(left.num_values, right.num_values);
    assert_eq!(left.expanded_binary_bytes, right.expanded_binary_bytes);
    assert_eq!(left.decoded_bytes, right.decoded_bytes);
    assert_eq!(left.dictionary_bytes, right.dictionary_bytes);
    assert_eq!(left.dictionary_values, right.dictionary_values);
    assert_eq!(left.owned_bytes, right.owned_bytes);
    assert_eq!(left.work_steps, right.work_steps);
    assert_eq!(left.pages.len(), right.pages.len());
    for (left, right) in left.pages.iter().zip(&right.pages) {
        assert_eq!(left.num_rows, right.num_rows);
        assert_eq!(format!("{:?}", left.page), format!("{:?}", right.page));
    }
}

#[test]
fn compact_column_buffer_keeps_absolute_dictionary_positions_crc_and_work() {
    let body = 42i32.to_le_bytes().to_vec();
    let dictionary = PageHeader::new(
        PageType::DICTIONARY_PAGE,
        4,
        4,
        Some(crc32fast::hash(&body) as i32),
        None,
        None,
        DictionaryPageHeader::new(1, WireEncoding::PLAIN_DICTIONARY, false),
        None,
    );
    let indices = vec![0, 2];
    let mut data = data_header(1, WireEncoding::RLE_DICTIONARY, indices.len());
    data.crc = Some(crc32fast::hash(&indices) as i32);
    let (source, metadata) = chunk(
        Type::INT32,
        0,
        0,
        &[(dictionary, body), (data, indices)],
        1,
        Compression::UNCOMPRESSED,
    );
    let limits = PhysicalLimits::default();
    for implicit_dictionary in [false, true] {
        let original = if implicit_dictionary {
            metadata
                .clone()
                .into_builder()
                .set_dictionary_page_offset(None)
                .set_data_page_offset(4)
                .build()
                .unwrap()
        } else {
            metadata.clone()
        };
        let mut original_control = Control::default();
        let expected =
            scan_column(&source, &original, false, &limits, &mut original_control).unwrap();
        // A real absolute position beyond both the current 8 MiB profile and
        // u32 addressing; this private buffer test grants no larger source API.
        let delta = 1i64 << 34;
        let relocated = original
            .clone()
            .into_builder()
            .set_data_page_offset(original.data_page_offset() + delta)
            .set_dictionary_page_offset(original.dictionary_page_offset().map(|n| n + delta))
            .build()
            .unwrap();
        let mut compact_control = Control::default();
        let scan = ColumnScan::new(&relocated, &limits, &mut compact_control).unwrap();
        let absolute_start = scan.start;
        let actual = scan_column_buffer(
            &source[4..],
            absolute_start,
            scan,
            &relocated,
            false,
            &limits,
            &mut compact_control,
        )
        .unwrap();
        assert_same_column(&expected, &actual);
        assert_eq!(original_control.checks, compact_control.checks);
        let mut bad = source[4..].to_vec();
        *bad.last_mut().unwrap() ^= 1;
        let mut control = Control::default();
        let scan = ColumnScan::new(&relocated, &limits, &mut control).unwrap();
        assert!(matches!(
            scan_column_buffer(
                &bad,
                absolute_start,
                scan,
                &relocated,
                false,
                &limits,
                &mut control
            ),
            Err(PhysicalError::Invalid("page-crc"))
        ));
    }
}

#[test]
fn compact_column_origin_and_extent_refuse_before_page_parsing() {
    let (source, metadata) = chunk(
        Type::INT32,
        0,
        0,
        &[(
            data_header(1, WireEncoding::PLAIN, 4),
            1i32.to_le_bytes().to_vec(),
        )],
        1,
        Compression::UNCOMPRESSED,
    );
    let limits = PhysicalLimits::default();
    for (start, length) in [(5, source.len() - 4), (4, source.len() - 5)] {
        let mut control = Control::default();
        let scan = ColumnScan::new(&metadata, &limits, &mut control).unwrap();
        assert!(matches!(
            scan_column_buffer(
                &source[4..4 + length],
                start,
                scan,
                &metadata,
                false,
                &limits,
                &mut control
            ),
            Err(PhysicalError::Invalid("column-extent"))
        ));
        assert_eq!(control.checks, 1, "no Page header or decoder was entered");
    }
}

#[test]
fn compact_zero_column_preserves_zero_work_and_entry_exit_checkpoints() {
    let (source, metadata) = chunk(Type::INT32, 0, 0, &[], 0, Compression::UNCOMPRESSED);
    let limits = PhysicalLimits {
        max_column_values: 0,
        max_pages: 0,
        max_decoded_bytes: 0,
        max_work_steps: 0,
        ..PhysicalLimits::default()
    };
    let mut original_control = Control::default();
    let expected = scan_column(&source, &metadata, false, &limits, &mut original_control).unwrap();
    let relocated = metadata
        .into_builder()
        .set_data_page_offset(1i64 << 34)
        .build()
        .unwrap();
    let mut compact_control = Control::default();
    let scan = ColumnScan::new(&relocated, &limits, &mut compact_control).unwrap();
    let actual = scan_column_buffer(
        &[],
        scan.start,
        scan,
        &relocated,
        false,
        &limits,
        &mut compact_control,
    )
    .unwrap();
    assert_same_column(&expected, &actual);
    assert_eq!(actual.work_steps, 0);
    assert_eq!(actual.owned_bytes, 0);
    assert_eq!((original_control.checks, compact_control.checks), (2, 2));
}

fn hudi_decimal_metadata(original: &ColumnChunkMetaData, kind: Type) -> ColumnChunkMetaData {
    use parquet::basic::ConvertedType;
    let primitive = SchemaType::primitive_type_builder("x", kind)
        .with_repetition(Repetition::REQUIRED)
        .with_precision(10)
        .with_scale(5)
        .with_converted_type(ConvertedType::DECIMAL);
    let primitive = if kind == Type::FIXED_LEN_BYTE_ARRAY {
        primitive.with_length(5)
    } else {
        primitive
    };
    let descriptor = Arc::new(ColumnDescriptor::new(
        Arc::new(primitive.build().unwrap()),
        0,
        0,
        ColumnPath::new(vec!["x".into()]),
    ));
    ColumnChunkMetaData::builder(descriptor)
        .set_num_values(original.num_values())
        .set_compression(Compression::UNCOMPRESSED)
        .set_data_page_offset(original.data_page_offset())
        .set_dictionary_page_offset(original.dictionary_page_offset())
        .set_total_compressed_size(original.compressed_size())
        .set_total_uncompressed_size(original.uncompressed_size())
        .build()
        .unwrap()
}
#[test]
fn hudi_decimal_dictionary_checks_unused_entries_before_arrow() {
    for kind in [Type::FIXED_LEN_BYTE_ARRAY, Type::INT64] {
        let decimal = |value: i64| {
            if kind == Type::INT64 {
                value.to_le_bytes().to_vec()
            } else {
                value.to_be_bytes()[3..].to_vec()
            }
        };
        let unused = if kind == Type::INT64 {
            vec![
                9_999_999_999,
                -10_000_000_000,
                10_000_000_000,
                i64::MIN,
                i64::MAX,
            ]
        } else {
            vec![9_999_999_999, -10_000_000_000, 10_000_000_000]
        };
        for unused in unused {
            let body = [decimal(7), decimal(unused)].concat();
            let size = body.len() as i32;
            let dict = PageHeader::new(
                PageType::DICTIONARY_PAGE,
                size,
                size,
                None,
                None,
                None,
                DictionaryPageHeader::new(2, WireEncoding::PLAIN, false),
                None,
            );
            let data = data_header(1, WireEncoding::RLE_DICTIONARY, 2);
            let (source, original) = chunk(
                Type::INT32,
                0,
                0,
                &[(dict, body), (data, vec![0, 2])],
                1,
                Compression::UNCOMPRESSED,
            );
            let metadata = hudi_decimal_metadata(&original, kind);
            // Data references only entry0; every unused entry1 must also fit.
            let checked = scan_column_with_options(
                &source,
                &metadata,
                false,
                &PhysicalLimits::default(),
                super::super::PhysicalOptions::hudi_v6_cow(),
                &mut Control::default(),
            );
            if unused == 9_999_999_999 {
                assert_eq!(checked.unwrap().dictionary_values, 2);
            } else {
                assert!(matches!(
                    checked,
                    Err(PhysicalError::Invalid("decimal-precision"))
                ));
            }
            assert!(matches!(
                scan_column(
                    &source,
                    &metadata,
                    false,
                    &PhysicalLimits::default(),
                    &mut Control::default()
                ),
                Err(PhysicalError::Unsupported("physical-scalar"))
            ));
        }
    }
}

#[test]
fn hudi_int64_decimal_plain_page_precision_precedes_any_value_decoder() {
    for value in [
        -9_999_999_999i64,
        9_999_999_999,
        -10_000_000_000,
        10_000_000_000,
        i64::MIN,
        i64::MAX,
    ] {
        let body = value.to_le_bytes().to_vec();
        let (source, original) = chunk(
            Type::INT64,
            0,
            0,
            &[(data_header(1, WireEncoding::PLAIN, 8), body)],
            1,
            Compression::UNCOMPRESSED,
        );
        let metadata = hudi_decimal_metadata(&original, Type::INT64);
        let result = scan_column_with_options(
            &source,
            &metadata,
            false,
            &PhysicalLimits::default(),
            super::super::PhysicalOptions::hudi_v6_cow(),
            &mut Control::default(),
        );
        if (-9_999_999_999..=9_999_999_999).contains(&value) {
            assert_eq!(result.unwrap().num_values, 1);
        } else {
            assert!(matches!(
                result,
                Err(PhysicalError::Invalid("decimal-precision"))
            ));
        }
        // The identical bytes under an ordinary unannotated INT64 remain valid.
        scan_column(
            &source,
            &original,
            false,
            &PhysicalLimits::default(),
            &mut Control::default(),
        )
        .unwrap();
    }
}

#[test]
fn double_requires_explicit_scan_and_exact_eight_byte_plain_values() {
    let bits = [
        0x7ff8_1234_5678_9abcu64,
        0x8000_0000_0000_0000,
        0x7ff0_0000_0000_0000,
    ];
    let body = bits
        .into_iter()
        .flat_map(u64::to_le_bytes)
        .collect::<Vec<_>>();
    for length in [body.len() - 1, body.len(), body.len() + 1] {
        let mut payload = body.clone();
        payload.resize(length, 0);
        let header = data_header(3, WireEncoding::PLAIN, length);
        let (source, metadata) = chunk(
            Type::DOUBLE,
            0,
            0,
            &[(header, payload)],
            3,
            Compression::UNCOMPRESSED,
        );
        let limits = PhysicalLimits::default();
        assert!(matches!(
            ColumnScan::new(&metadata, &limits, &mut Control::default()),
            Err(PhysicalError::Unsupported("physical-scalar"))
        ));
        let mut control = Control::default();
        let scan = ColumnScan::new_flat_owned(&metadata, &limits, &mut control).unwrap();
        let start = scan.start as usize;
        let end = scan.end as usize;
        let checked = scan_column_buffer(
            &source[start..end],
            scan.start,
            scan,
            &metadata,
            false,
            &limits,
            &mut control,
        );
        if length == body.len() {
            let checked = checked.unwrap();
            assert_eq!(checked.num_values, 3);
            assert_eq!(checked.num_rows, 3);
            assert_eq!(checked.expanded_binary_bytes, 0);
        } else {
            assert!(matches!(
                checked,
                Err(PhysicalError::Invalid("plain-value-extent"))
            ));
        }
    }
}
