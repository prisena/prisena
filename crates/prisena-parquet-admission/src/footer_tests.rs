use super::*;
use std::convert::Infallible;

fn trusted_footer(bytes: &[u8]) -> &[u8] {
    assert_eq!(&bytes[bytes.len() - 4..], b"PAR1");
    let tail = bytes.len() - 8;
    let length = u32::from_le_bytes(bytes[tail..tail + 4].try_into().unwrap()) as usize;
    &bytes[tail - length..tail]
}

#[test]
fn canonical_fixture_counts_are_wire_declarations_and_match_trusted_reference() {
    let source = include_bytes!("../../../test-data/prisena-demo.parquet");
    let footer = trusted_footer(source);
    let stats =
        preflight_footer(footer, &FooterLimits::default(), || Ok::<_, Infallible>(())).unwrap();
    // This materializer sees only this immutable, tracked trusted fixture.
    // No malformed or caller-provided byte string reaches it in this module.
    let reference =
        parquet::file::metadata::ParquetMetaDataReader::decode_metadata(footer).unwrap();
    assert_eq!(stats.input_bytes, footer.len());
    assert_eq!(stats.declared_rows, 6000);
    assert_eq!(
        stats.declared_rows,
        reference.file_metadata().num_rows() as u64
    );
    assert_eq!(stats.row_groups, 12);
    assert_eq!(stats.row_groups, reference.num_row_groups());
    assert_eq!(stats.column_chunks, 180);
    assert_eq!(stats.row_group_rows, 6000);
    assert_eq!(
        stats.column_values,
        reference
            .row_groups()
            .iter()
            .flat_map(|group| group.columns())
            .map(|column| column.num_values() as u64)
            .sum::<u64>()
    );
    assert!(stats.schema_elements > 15);
    assert!(stats.text_bytes > 0 && stats.binary_bytes >= stats.text_bytes);
}

#[test]
fn immutable_checkpoint_and_sidecar_footers_pass_protocol_only() {
    for source in [
        include_bytes!("../../../spikes/delta-plugin-reintroduction/fixtures/simple_table_with_checkpoint/_delta_log/00000000000000000010.checkpoint.parquet").as_slice(),
        include_bytes!("../../../spikes/delta-plugin-reintroduction/fixtures/checkpoint-v2-table/_delta_log/_sidecars/00000000000000000008.checkpoint.0000000001.0000000001.d55fb2cb-b8d3-4362-8572-c52142a9da1f.parquet").as_slice(),
    ] {
        let footer = trusted_footer(source);
        let stats = preflight_footer(footer, &FooterLimits::default(), || Ok::<_, Infallible>(())).unwrap();
        // These exact P1 inventoried bytes are trusted test inputs only.
        let reference = parquet::file::metadata::ParquetMetaDataReader::decode_metadata(footer).unwrap();
        assert_eq!(stats.declared_rows, reference.file_metadata().num_rows() as u64);
        assert_eq!(stats.row_groups, reference.num_row_groups());
        assert_eq!(stats.column_chunks, reference.row_groups().iter().map(|g| g.num_columns()).sum::<usize>());
    }
}

fn parse_shape(schema: NodeKind, body: &[u8]) -> Result<FooterStats, FooterError<Infallible>> {
    let limits = FooterLimits::default();
    let mut p = Parser {
        bytes: body,
        at: 0,
        limits: &limits,
        checkpoint: || Ok(()),
        next_check: CHECKPOINT_STEPS,
        #[cfg(feature = "physical")]
        strict: false,
        #[cfg(feature = "physical")]
        capture: None,
        #[cfg(feature = "physical")]
        field_owner: NodeKind::Unknown,
        #[cfg(feature = "physical")]
        field_id: 0,
        #[cfg(feature = "physical")]
        field_boolean: false,
        stats: FooterStats::default(),
    };
    p.structure(schema, 0)?;
    assert_eq!(p.at, body.len());
    Ok(p.stats)
}

/// The same walk under the physical reader's closed strict profile.
#[cfg(feature = "physical")]
fn parse_strict_shape(
    schema: NodeKind,
    body: &[u8],
) -> Result<FooterStats, FooterError<Infallible>> {
    let limits = FooterLimits::default();
    let mut p = Parser {
        bytes: body,
        at: 0,
        limits: &limits,
        checkpoint: || Ok(()),
        next_check: CHECKPOINT_STEPS,
        strict: true,
        capture: None,
        field_owner: NodeKind::Unknown,
        field_id: 0,
        field_boolean: false,
        stats: FooterStats::default(),
    };
    p.structure(schema, 0)?;
    assert_eq!(p.at, body.len());
    Ok(p.stats)
}

#[test]
fn parquet_60_orders_nan_counts_and_the_file_marker_have_exact_shape() {
    // IEEE 754 total order (2) and INT96 timestamp order (3) are empty markers.
    for header in [0x2c, 0x3c] {
        assert!(parse_shape(NodeKind::ColumnOrder, &[header, 0, 0]).is_ok());
        assert!(matches!(
            parse_shape(NodeKind::ColumnOrder, &[header, 0x13, 5, 0, 0]),
            Err(FooterError::Syntax {
                kind: FooterSyntax::NonEmptyMarker,
                ..
            })
        ));
    }
    // The FILE logical type (19) is an empty marker after a long-form header.
    assert!(parse_shape(NodeKind::LogicalType, &[0x0c, 0x26, 0, 0]).is_ok());
    assert!(matches!(
        parse_shape(NodeKind::LogicalType, &[0x0c, 0x26, 0x13, 5, 0, 0]),
        Err(FooterError::Syntax {
            kind: FooterSyntax::NonEmptyMarker,
            ..
        })
    ));
    // Statistics.nan_count (9) is a non-negative i64.
    assert!(parse_shape(NodeKind::Statistics, &[0x96, 2, 0]).is_ok());
    assert!(matches!(
        parse_shape(NodeKind::Statistics, &[0x96, 1, 0]),
        Err(FooterError::Syntax {
            kind: FooterSyntax::NegativeValue,
            ..
        })
    ));
}

/// Parquet 60 writes these orders and NaN counts for every floating-point or
/// INT96 column, so the strict profile admits them; FILE stays unadmitted.
#[cfg(feature = "physical")]
#[test]
fn the_strict_profile_admits_parquet_60_orders_and_nan_counts_but_not_file() {
    assert!(parse_strict_shape(NodeKind::ColumnOrder, &[0x2c, 0, 0]).is_ok());
    assert!(parse_strict_shape(NodeKind::ColumnOrder, &[0x3c, 0, 0]).is_ok());
    assert!(parse_strict_shape(NodeKind::Statistics, &[0x96, 2, 0]).is_ok());
    assert!(matches!(
        parse_strict_shape(NodeKind::LogicalType, &[0x0c, 0x26, 0, 0]),
        Err(FooterError::Syntax {
            kind: FooterSyntax::UnadmittedField,
            ..
        })
    ));
}

#[test]
fn current_logical_and_crypto_shapes_preserve_known_text_and_binary_distinction() {
    // LogicalType.Variant{specification_version:i8}; payload byte, not varint.
    assert!(parse_shape(NodeKind::LogicalType, &[0x0c, 32, 0x13, 1, 0, 0]).is_ok());
    // LogicalType.Geometry{crs:string}; plain valid UTF-8 is checked.
    assert!(parse_shape(NodeKind::LogicalType, &[0x0c, 34, 0x18, 1, b'x', 0, 0]).is_ok());
    assert!(matches!(
        parse_shape(NodeKind::LogicalType, &[0x0c, 34, 0x18, 1, 255, 0, 0]),
        Err(FooterError::Syntax {
            kind: FooterSyntax::InvalidUtf8,
            ..
        })
    ));
    // EncryptionAlgorithm.AES_GCM_CTR_V1{aad_prefix:binary,supply_aad_prefix:bool}.
    assert!(
        parse_shape(
            NodeKind::EncryptionAlgorithm,
            &[0x2c, 0x18, 1, 255, 0x21, 0, 0]
        )
        .is_ok()
    );
    // ColumnCryptoMetaData.ENCRYPTION_WITH_COLUMN_KEY{path:list<string>, key:binary}.
    assert!(
        parse_shape(
            NodeKind::ColumnCrypto,
            &[0x2c, 0x19, 0x18, 1, b'x', 0x18, 1, 255, 0, 0]
        )
        .is_ok()
    );
    // Geography.algorithm is i32, unlike Variant.specification_version (byte).
    assert!(matches!(
        parse_shape(NodeKind::Geography, &[0x26, 2, 0]),
        Err(FooterError::Syntax {
            kind: FooterSyntax::WrongFieldType,
            ..
        })
    ));
}

#[test]
fn known_unions_and_markers_have_exact_shape() {
    for schema in [
        NodeKind::ColumnOrder,
        NodeKind::LogicalType,
        NodeKind::TimeUnit,
        NodeKind::EncryptionAlgorithm,
        NodeKind::ColumnCrypto,
    ] {
        assert!(matches!(
            parse_shape(schema, &[0]),
            Err(FooterError::Syntax {
                kind: FooterSyntax::InvalidUnion,
                ..
            })
        ));
    }
    assert!(parse_shape(NodeKind::ColumnOrder, &[0x1c, 0, 0]).is_ok());
    assert!(matches!(
        parse_shape(NodeKind::ColumnOrder, &[0x1c, 0x13, 5, 0, 0]),
        Err(FooterError::Syntax {
            kind: FooterSyntax::NonEmptyMarker,
            ..
        })
    ));
    assert!(matches!(
        parse_shape(NodeKind::TimeUnit, &[0x1c, 0, 0x1c, 0, 0]),
        Err(FooterError::Syntax {
            kind: FooterSyntax::InvalidUnion,
            ..
        })
    ));
    // The unknown reserved LogicalType ID9 still has a bounded generic payload.
    assert!(parse_shape(NodeKind::LogicalType, &[0x9c, 0x18, 1, 255, 0, 0]).is_ok());
}

#[test]
fn statistics_and_histogram_counts_reject_negative_declarations() {
    assert!(matches!(
        parse_shape(NodeKind::Statistics, &[0x36, 1, 0]),
        Err(FooterError::Syntax {
            kind: FooterSyntax::NegativeValue,
            ..
        })
    ));
    // SizeStatistics definition histogram list<i64> with one negative item.
    assert!(matches!(
        parse_shape(NodeKind::SizeStatistics, &[0x39, 0x16, 1, 0]),
        Err(FooterError::Syntax {
            kind: FooterSyntax::NegativeValue,
            ..
        })
    ));
    // RowGroup.ordinal i16 must not silently narrow a wire value32768.
    assert!(matches!(
        parse_shape(NodeKind::RowGroup, &[0x74, 0x80, 0x80, 4, 0]),
        Err(FooterError::Syntax {
            kind: FooterSyntax::IntegerOverflow,
            ..
        })
    ));
    // A known list's outer tag is checked before interpreting its bytes.
    assert!(matches!(
        parse_shape(NodeKind::ColumnMetadata, &[0x2b, 0, 0]),
        Err(FooterError::Syntax {
            kind: FooterSyntax::WrongFieldType,
            ..
        })
    ));
}

#[test]
fn schema_child_count_uses_the_schema_element_ceiling_without_claiming_topology() {
    // One schema element whose declared child count is two is deliberately
    // NOT a coherent flattened tree. Protocol/count preflight does not build
    // that tree and these bytes never reach an upstream materializer.
    let prefix = [0x15, 2, 0x19, 0x1c, 0x48, 1, b'r', 0x15];
    let suffix = [0, 0x16, 0, 0x19, 0x0c, 0];
    let bytes = [&prefix[..], &[4][..], &suffix[..]].concat();
    let mut limits = FooterLimits {
        max_schema_elements: 2,
        ..FooterLimits::default()
    };
    let stats = preflight_footer(&bytes, &limits, || Ok::<_, Infallible>(())).unwrap();
    assert_eq!(stats.schema_elements, 1);
    limits.max_schema_elements = 1;
    assert!(matches!(
        preflight_footer(&bytes, &limits, || Ok::<_, Infallible>(())),
        Err(FooterError::Limit {
            axis: FooterLimit::SchemaElements,
            ..
        })
    ));
    // i32::MAX is representable Compact i32, but exceeds the profile cap.
    let huge = [
        &prefix[..],
        &[0xfe, 0xff, 0xff, 0xff, 0x0f][..],
        &suffix[..],
    ]
    .concat();
    assert!(matches!(
        preflight_footer(&huge, &FooterLimits::default(), || Ok::<_, Infallible>(())),
        Err(FooterError::Limit {
            axis: FooterLimit::SchemaElements,
            ..
        })
    ));
    let negative = [&prefix[..], &[1][..], &suffix[..]].concat();
    assert!(matches!(
        preflight_footer(&negative, &FooterLimits::default(), || Ok::<_, Infallible>(
            ()
        )),
        Err(FooterError::Syntax {
            kind: FooterSyntax::NegativeValue,
            ..
        })
    ));
}

#[test]
fn neutral_footer_policy_keeps_original256k_64k_256k_ceilings() {
    for axis in [
        FooterLimit::InputBytes,
        FooterLimit::BinaryBytes,
        FooterLimit::TotalBinaryBytes,
    ] {
        let mut limits = FooterLimits::default();
        match axis {
            FooterLimit::InputBytes => limits.max_input_bytes += 1,
            FooterLimit::BinaryBytes => limits.max_binary_bytes += 1,
            FooterLimit::TotalBinaryBytes => limits.max_total_binary_bytes += 1,
            _ => unreachable!(),
        }
        assert!(
            matches!(preflight_footer(&[0], &limits, || Ok::<_, Infallible>(())),
            Err(FooterError::InvalidPolicy { axis: actual }) if actual == axis)
        );
    }
}
