//! Full immutable members, not source selection or semantic table snapshots.
use super::*;
use crate::physical::{PhysicalOptions, prepare_with_options};
use bytes::Bytes;
use parquet::arrow::arrow_reader::{ArrowReaderOptions, ParquetRecordBatchReaderBuilder};
use parquet::file::writer::SerializedFileWriter;
use parquet::schema::parser::parse_message_type;
include!("hudi_v6_fixture_sources.rs");

#[test]
fn all23_official_v6_members_decode_complete_schemas_against_trusted_reader() {
    assert_eq!(OFFICIAL_V6_MEMBERS.len(), 23);
    for &(name, source) in OFFICIAL_V6_MEMBERS {
        let mut control = Control::new();
        let prepared = prepare_with_options(
            source,
            PhysicalLimits::hudi_v6_cow(),
            PhysicalOptions::hudi_v6_cow(),
            &mut control,
        )
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let selected = (0..prepared.schema().num_columns()).collect::<Vec<_>>();
        // Only these immutable original bytes reach the stock reference reader.
        // Embedded Arrow hints never direct either schema in this comparison.
        let options = ArrowReaderOptions::new().with_skip_arrow_metadata(true);
        let mut reference = ParquetRecordBatchReaderBuilder::try_new_with_options(
            Bytes::from_static(source),
            options,
        )
        .unwrap()
        .with_batch_size(1)
        .build()
        .unwrap();
        let mut rows = 0;
        let stats = prepared
            .visit_batches(&selected, 1, &mut control, |actual, _| {
                let expected = reference
                    .next()
                    .expect("same physical batch count")
                    .unwrap();
                assert_eq!(actual.num_rows(), expected.num_rows(), "{name}");
                assert_eq!(actual.num_columns(), expected.num_columns(), "{name}");
                for index in 0..actual.num_columns() {
                    assert_eq!(
                        actual.schema().field(index).name(),
                        expected.schema().field(index).name(),
                        "{name}"
                    );
                    assert_eq!(
                        actual.column(index).to_data(),
                        expected.column(index).to_data(),
                        "{name}/column{index}"
                    );
                }
                rows += actual.num_rows();
                Ok(())
            })
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert!(reference.next().is_none(), "{name}");
        assert_eq!(stats.rows, rows, "{name}");
        assert!(rows > 0, "nonempty inventoried member {name}");
        drop(prepared);
        control.assert_drained();
    }
}
fn schema_only(text: &str) -> Vec<u8> {
    let schema = Arc::new(parse_message_type(text).unwrap());
    let properties = Arc::new(
        WriterProperties::builder()
            .set_statistics_enabled(EnabledStatistics::None)
            .build(),
    );
    let mut bytes = Vec::new();
    SerializedFileWriter::new(&mut bytes, schema, properties)
        .unwrap()
        .close()
        .unwrap();
    bytes
}
#[test]
fn hudi_full_footer_admission_cannot_project_around_unsupported_other_column() {
    for declaration in [
        "OPTIONAL INT96 other;",
        "OPTIONAL INT64 other (TIMESTAMP(MICROS,false));",
        "OPTIONAL FIXED_LEN_BYTE_ARRAY(6) other (DECIMAL(10,5));",
        "OPTIONAL FIXED_LEN_BYTE_ARRAY(5) other (DECIMAL(10,4));",
    ] {
        let source = schema_only(&format!(
            "message source {{ REQUIRED INT32 id; {declaration} }}"
        ));
        let mut control = Control::new();
        let before = crate::physical::test_arrow_handoffs();
        let result = prepare_with_options(
            &source,
            PhysicalLimits::default(),
            PhysicalOptions::hudi_v6_cow(),
            &mut control,
        );
        assert!(
            matches!(result, Err(PhysicalError::Unsupported(_))),
            "{declaration}"
        );
        assert_eq!(crate::physical::test_arrow_handoffs(), before);
        control.assert_drained();
    }
}
#[test]
fn default_and_gzip_only_profiles_still_refuse_official_collection_forms() {
    let (_, source) = OFFICIAL_V6_MEMBERS
        .iter()
        .find(|(name, _)| name.contains("no_metafields"))
        .copied()
        .unwrap();
    for options in [PhysicalOptions::default(), PhysicalOptions::gzip_pages()] {
        let mut control = Control::new();
        let before = crate::physical::test_arrow_handoffs();
        assert!(matches!(
            prepare_with_options(source, PhysicalLimits::default(), options, &mut control),
            Err(PhysicalError::Unsupported(_))
        ));
        assert_eq!(crate::physical::test_arrow_handoffs(), before);
        control.assert_drained();
    }
}

fn footer_of(source: &[u8]) -> &[u8] {
    let tail = source.len() - 8;
    let length = u32::from_le_bytes(source[tail..tail + 4].try_into().unwrap()) as usize;
    &source[tail - length..tail]
}
fn footer_walk(
    bytes: &[u8],
    limits: &crate::FooterLimits,
) -> Result<crate::FooterStats, crate::FooterError<std::convert::Infallible>> {
    crate::footer::physical_footer_profile(
        bytes,
        limits,
        None,
        || Ok(()),
        crate::footer::PhysicalFooterProfile::HudiV6,
    )
}
#[test]
fn real20_large_hudi_kv_footers_fit_only_the_explicit_narrowable_profile() {
    let mut large = 0;
    for &(_, source) in OFFICIAL_V6_MEMBERS {
        let footer = footer_of(source);
        let limits = PhysicalLimits::hudi_v6_cow().footer;
        let (result, measured) = count_allocations(|| footer_walk(footer, &limits));
        let stats = result.unwrap();
        assert_eq!(measured.calls, 0);
        assert!(stats.binary_bytes <= footer.len());
        if footer.len() > crate::FooterLimits::default().max_input_bytes {
            large += 1;
            assert!(matches!(
                crate::preflight_footer(footer, &crate::FooterLimits::default(), || Ok::<
                    _,
                    std::convert::Infallible,
                >(
                    ()
                )),
                Err(crate::FooterError::Limit {
                    axis: crate::FooterLimit::InputBytes,
                    ..
                })
            ));
            // Exact independently inventoried bloom-filter text length. The
            // checked walker visits it as opaque known text, never a bloom parser.
            let mut narrowed = limits;
            narrowed.max_binary_bytes = 431380;
            footer_walk(footer, &narrowed).unwrap();
            narrowed.max_binary_bytes -= 1;
            assert!(matches!(
                footer_walk(footer, &narrowed),
                Err(crate::FooterError::Limit {
                    axis: crate::FooterLimit::BinaryBytes,
                    ..
                })
            ));
        }
        let mut exact = limits;
        exact.max_input_bytes = footer.len();
        exact.max_total_binary_bytes = stats.binary_bytes;
        exact.max_work_steps = stats.work_steps;
        footer_walk(footer, &exact).unwrap();
        for axis in [
            crate::FooterLimit::InputBytes,
            crate::FooterLimit::TotalBinaryBytes,
            crate::FooterLimit::WorkSteps,
        ] {
            let mut less = exact;
            match axis {
                crate::FooterLimit::InputBytes => less.max_input_bytes -= 1,
                crate::FooterLimit::TotalBinaryBytes => less.max_total_binary_bytes -= 1,
                crate::FooterLimit::WorkSteps => less.max_work_steps -= 1,
                _ => unreachable!(),
            }
            let (result, measured) = count_allocations(|| footer_walk(footer, &less));
            assert!(
                matches!(result, Err(crate::FooterError::Limit { axis: actual, .. }) if actual == axis)
            );
            assert_eq!(measured.calls, 0);
        }
    }
    assert_eq!(large, 20);
}
#[test]
fn hudi_footer_policy_caps_are_exact_and_do_not_raise_caller_limits() {
    let (_, large) = OFFICIAL_V6_MEMBERS
        .iter()
        .find(|(_, source)| footer_of(source).len() > 262144)
        .copied()
        .unwrap();
    let footer = footer_of(large);
    let limits = PhysicalLimits::hudi_v6_cow();
    assert_eq!(limits.footer.max_input_bytes, 512 * 1024);
    assert_eq!(limits.footer.max_binary_bytes, 512 * 1024);
    assert_eq!(limits.footer.max_total_binary_bytes, 512 * 1024);
    for axis in [
        crate::FooterLimit::InputBytes,
        crate::FooterLimit::BinaryBytes,
        crate::FooterLimit::TotalBinaryBytes,
    ] {
        let mut wider = limits.footer;
        match axis {
            crate::FooterLimit::InputBytes => wider.max_input_bytes += 1,
            crate::FooterLimit::BinaryBytes => wider.max_binary_bytes += 1,
            crate::FooterLimit::TotalBinaryBytes => wider.max_total_binary_bytes += 1,
            _ => unreachable!(),
        }
        assert!(
            matches!(footer_walk(footer, &wider), Err(crate::FooterError::InvalidPolicy { axis: actual }) if actual == axis)
        );
    }
    for options in [PhysicalOptions::default(), PhysicalOptions::gzip_pages()] {
        let mut control = Control::new();
        assert!(matches!(
            prepare_with_options(large, limits, options, &mut control),
            Err(PhysicalError::Footer(
                crate::FooterError::InvalidPolicy { .. }
            ))
        ));
        control.assert_drained();
    }
    let mut control = Control::new();
    // The selected Hudi option does not silently upgrade a passed256KiB bound.
    let (result, measured) = count_allocations(|| {
        prepare_with_options(
            large,
            PhysicalLimits::default(),
            PhysicalOptions::hudi_v6_cow(),
            &mut control,
        )
    });
    assert!(matches!(
        result,
        Err(PhysicalError::Footer(crate::FooterError::Limit {
            axis: crate::FooterLimit::InputBytes,
            ..
        }))
    ));
    assert_eq!(measured.calls, 0);
    control.assert_drained();
}
#[test]
fn hudi_large_known_text_keeps_utf8_and_original_interruption_failures() {
    let (_, large) = OFFICIAL_V6_MEMBERS
        .iter()
        .find(|(_, source)| footer_of(source).len() > 262144)
        .copied()
        .unwrap();
    let mut footer = footer_of(large).to_vec();
    let key = b"org.apache.hudi.bloomfilter";
    let at = footer
        .windows(key.len())
        .position(|bytes| bytes == key)
        .unwrap();
    // This exact original fixture's431380B value uses one known-text field tag
    // and its three-byte length. No malformed value reaches a materializer.
    let start = at + key.len() + 1 + 3;
    assert!(footer[start..start + 431380].is_ascii());
    footer[start + 200000] = 255;
    assert!(matches!(
        footer_walk(&footer, &PhysicalLimits::hudi_v6_cow().footer),
        Err(crate::FooterError::Syntax {
            kind: crate::FooterSyntax::InvalidUtf8,
            ..
        })
    ));
    let limits = PhysicalLimits::hudi_v6_cow().footer;
    let original = footer_of(large);
    let mut checks = 0;
    crate::footer::physical_footer_profile(
        original,
        &limits,
        None,
        || {
            checks += 1;
            Ok::<_, usize>(())
        },
        crate::footer::PhysicalFooterProfile::HudiV6,
    )
    .unwrap();
    for stop in [0, checks / 2, checks - 1] {
        let mut ordinal = 0;
        let result = crate::footer::physical_footer_profile(
            original,
            &limits,
            None,
            || {
                let current = ordinal;
                ordinal += 1;
                if current == stop { Err(stop) } else { Ok(()) }
            },
            crate::footer::PhysicalFooterProfile::HudiV6,
        );
        assert!(matches!(result, Err(crate::FooterError::Interrupted(actual)) if actual == stop));
    }
}

#[test]
fn original_v6_parquet_log_canonical_list_struct_decodes_against_the_trusted_reader() {
    // Existing exact original type5 content. This is an independent physical
    // reader oracle only, never native log/source or snapshot admission.
    const SOURCE: &[u8] = include_bytes!(
        "../../../../plugins/formats/hudi/native/checks/mor_identity/testdata/log-10-content.parquet"
    );
    checked_canonical_rows(SOURCE);
}

fn checked_canonical_rows(source: &[u8]) {
    let mut control = Control::new();
    let prepared = prepare_with_options(
        source,
        PhysicalLimits::hudi_v6_cow(),
        PhysicalOptions::hudi_v6_cow(),
        &mut control,
    )
    .unwrap();
    let selected = (0..prepared.schema().num_columns()).collect::<Vec<_>>();
    let mut reference = ParquetRecordBatchReaderBuilder::try_new_with_options(
        Bytes::copy_from_slice(source),
        ArrowReaderOptions::new().with_skip_arrow_metadata(true),
    )
    .unwrap()
    .with_batch_size(1)
    .build()
    .unwrap();
    let mut rows = 0;
    let stats = prepared
        .visit_batches(&selected, 1, &mut control, |actual, _| {
            let expected = reference.next().expect("same physical rows").unwrap();
            assert_eq!(actual.schema(), expected.schema());
            assert_eq!(actual.num_rows(), expected.num_rows());
            for (a, b) in actual.columns().iter().zip(expected.columns()) {
                assert_eq!(a.to_data(), b.to_data());
            }
            rows += actual.num_rows();
            Ok(())
        })
        .unwrap();
    assert!(rows > 0);
    assert_eq!(stats.rows, rows);
    assert!(reference.next().is_none());
    drop(prepared);
    control.assert_drained();
}

#[test]
fn canonical_list_struct_null_empty_null_element_and_null_fields_reach_checked_rows_unchanged() {
    use arrow_array::{Array, Int32Array, ListArray, RecordBatch, StringArray, StructArray};
    use arrow_buffer::{NullBuffer, OffsetBuffer, ScalarBuffer};
    use arrow_schema::{DataType, Field, Schema};
    use parquet::arrow::ArrowWriter;
    let entry = StructArray::new(
        vec![
            Arc::new(Field::new("a", DataType::Utf8, true)),
            Arc::new(Field::new("b", DataType::Int32, true)),
        ]
        .into(),
        vec![
            Arc::new(StringArray::from(vec![None, None, Some("x"), None])),
            Arc::new(Int32Array::from(vec![None, Some(7), None, Some(9)])),
        ],
        Some(NullBuffer::from(vec![false, true, true, true])),
    );
    let list = ListArray::new(
        Arc::new(Field::new("element", entry.data_type().clone(), true)),
        OffsetBuffer::new(ScalarBuffer::from(vec![0, 0, 0, 1, 2, 4])),
        Arc::new(entry),
        Some(NullBuffer::from(vec![false, true, true, true, true])),
    );
    let schema = Arc::new(Schema::new(vec![Field::new(
        "xs",
        list.data_type().clone(),
        true,
    )]));
    let batch = RecordBatch::try_new(schema.clone(), vec![Arc::new(list)]).unwrap();
    let properties = WriterProperties::builder()
        .set_compression(Compression::UNCOMPRESSED)
        .set_dictionary_enabled(false)
        .set_statistics_enabled(EnabledStatistics::None)
        .build();
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new(&mut bytes, schema, Some(properties)).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    checked_canonical_rows(&bytes);
    for options in [PhysicalOptions::default(), PhysicalOptions::gzip_pages()] {
        let mut control = Control::new();
        let before = crate::physical::test_arrow_handoffs();
        assert!(matches!(
            prepare_with_options(&bytes, PhysicalLimits::default(), options, &mut control),
            Err(PhysicalError::Unsupported(_))
        ));
        assert_eq!(before, crate::physical::test_arrow_handoffs());
        control.assert_drained();
    }
}
