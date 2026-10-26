//! Private opt-in interface proof; original range/default/captured policy stays closed.
use super::*;
use arrow_array::Int8Array;
use parquet::data_type::Int32Type;

fn signed8_fixture(values: &[i32], dictionary: bool) -> Arc<[u8]> {
    signed8_groups_fixture(&[values], dictionary)
}
fn signed8_groups_fixture(groups: &[&[i32]], dictionary: bool) -> Arc<[u8]> {
    let schema = Arc::new(
        parse_message_type("message fixture { REQUIRED INT32 kind (INTEGER(8,true)); }").unwrap(),
    );
    let properties = Arc::new(
        WriterProperties::builder()
            .set_compression(Compression::UNCOMPRESSED)
            .set_dictionary_enabled(dictionary)
            .set_statistics_enabled(EnabledStatistics::None)
            .build(),
    );
    let mut bytes = Vec::new();
    let mut writer = SerializedFileWriter::new(&mut bytes, schema, properties).unwrap();
    for values in groups {
        let mut group = writer.next_row_group().unwrap();
        let mut column = group.next_column().unwrap().unwrap();
        column
            .typed::<Int32Type>()
            .write_batch(values, None, None)
            .unwrap();
        column.close().unwrap();
        group.close().unwrap();
    }
    writer.close().unwrap();
    bytes.into()
}

#[test]
fn explicit_signed8_policy_reads_literal_extrema_as_int8_while_default_refuses() {
    let bytes = signed8_fixture(&[-128, -1, 0, 1, 127], false);
    let mut control = Control::default();
    let (prepared, dropped) = prepared(
        Source::whole(bytes),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    assert!(matches!(
        prepared.reader(&[0], 2, control.clone()),
        Err(PhysicalError::Unsupported("selected-scalar-type"))
    ));
    let mut reader = prepared
        .reader_with_scalar_policy(
            &[0],
            2,
            RangeScalarPolicy::CheckedFlatSignedInt8,
            control.clone(),
        )
        .unwrap();
    let mut actual = Vec::new();
    for batch in reader.by_ref() {
        let batch = batch.unwrap();
        let array = batch
            .batch()
            .column(0)
            .as_any()
            .downcast_ref::<Int8Array>()
            .expect("explicit signed8 output must be Arrow Int8");
        actual.extend_from_slice(array.values());
    }
    assert_eq!(actual, [-128, -1, 0, 1, 127]);
    assert!(reader.is_complete());
    assert_eq!(reader.stats().rows, 5);
    drop(reader);
    drop(prepared);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(control.held(), 0);
}

fn raw_int32_fixture(annotation: &str, entries: &[i32], dictionary: bool) -> Arc<[u8]> {
    raw_int32_schema_fixture(
        &format!("message fixture {{ REQUIRED INT32 kind {annotation}; }}"),
        entries,
        dictionary,
    )
}
fn raw_int32_schema_fixture(schema: &str, entries: &[i32], dictionary: bool) -> Arc<[u8]> {
    // Hostile payloads are hand-framed. Only trusted descriptor metadata goes
    // through a reference serializer; no upstream value writer/reader sees them.
    let schema = Arc::new(SchemaDescriptor::new(Arc::new(
        parse_message_type(schema).unwrap(),
    )));
    let raw: Vec<u8> = entries.iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut pages = Vec::new();
    let dictionary_offset = if dictionary {
        let header = PageHeader::new(
            PageType::DICTIONARY_PAGE,
            raw.len() as i32,
            raw.len() as i32,
            Some(crc32fast::hash(&raw) as i32),
            None,
            None,
            DictionaryPageHeader::new(entries.len() as i32, WireEncoding::PLAIN, false),
            None,
        );
        pages.extend(encode_page(&header, &raw));
        Some(4)
    } else {
        None
    };
    let data_offset = 4 + pages.len();
    // With dictionary mode every row uses slot 0. Slot 1 is truly unused.
    let (body, rows, encoding) = if dictionary {
        (vec![1, 6, 0], 3, WireEncoding::RLE_DICTIONARY)
    } else {
        (raw, entries.len(), WireEncoding::PLAIN)
    };
    let header = PageHeader::new(
        PageType::DATA_PAGE,
        body.len() as i32,
        body.len() as i32,
        Some(crc32fast::hash(&body) as i32),
        DataPageHeader::new(
            rows as i32,
            encoding,
            WireEncoding::RLE,
            WireEncoding::BIT_PACKED,
            None,
        ),
        None,
        None,
        None,
    );
    pages.extend(encode_page(&header, &body));
    let column = ColumnChunkMetaData::builder(schema.column(0))
        .set_encodings(vec![
            Encoding::PLAIN,
            Encoding::RLE_DICTIONARY,
            Encoding::RLE,
        ])
        .set_num_values(rows as i64)
        .set_compression(Compression::UNCOMPRESSED)
        .set_data_page_offset(data_offset as i64)
        .set_dictionary_page_offset(dictionary_offset)
        .set_total_compressed_size(pages.len() as i64)
        .set_total_uncompressed_size(pages.len() as i64)
        .build()
        .unwrap();
    let group = RowGroupMetaData::builder(Arc::clone(&schema))
        .set_num_rows(rows as i64)
        .set_total_byte_size(pages.len() as i64)
        .set_column_metadata(vec![column])
        .build()
        .unwrap();
    let metadata = ParquetMetaData::new(
        FileMetaData::new(1, rows as i64, None, None, schema, None),
        vec![group],
    );
    let mut bytes = b"PAR1".to_vec();
    bytes.extend(pages);
    ParquetMetaDataWriter::new_with_tracked(TrackedWrite::new(&mut bytes), &metadata)
        .finish()
        .unwrap();
    bytes.into()
}

fn assert_domain_refusal(dictionary: bool, bad: i32) {
    let bytes = raw_int32_fixture("(INTEGER(8,true))", &[7, bad], dictionary);
    let mut control = Control::default();
    let (range, dropped) = prepared(
        Source::whole(bytes),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let before = (arrow_handoffs(), arrow_batch_handoffs());
    let mut reader = range
        .reader_with_scalar_policy(
            &[0],
            2,
            RangeScalarPolicy::CheckedFlatSignedInt8,
            control.clone(),
        )
        .unwrap();
    match reader
        .next()
        .expect("selected file must produce a rejection")
    {
        Err(PhysicalError::Invalid("signed-int8-range")) => {}
        Err(other) => panic!("wrong refusal: {other:?}"),
        Ok(batch) => panic!(
            "unchecked narrowing escaped before refusal: {:?}",
            batch.batch()
        ),
    }
    assert_eq!((arrow_handoffs(), arrow_batch_handoffs()), before);
    assert!(!reader.is_complete());
    assert!(reader.next().is_none());
    drop(reader);
    drop(range);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(control.held(), 0);
}
#[test]
fn out_of_domain_plain_negative_refuses_before_arrow() {
    assert_domain_refusal(false, -129);
}
#[test]
fn out_of_domain_plain_positive_refuses_before_arrow() {
    assert_domain_refusal(false, 128);
}
#[test]
fn out_of_domain_unused_dictionary_negative_refuses_before_arrow() {
    assert_domain_refusal(true, -129);
}
#[test]
fn out_of_domain_unused_dictionary_positive_refuses_before_arrow() {
    assert_domain_refusal(true, 128);
}

fn wire_footer(bytes: &[u8]) -> polars_parquet_format::FileMetaData {
    let start = footer_start(bytes);
    polars_parquet_format::FileMetaData::read_from_in_protocol(
        &mut polars_parquet_format::thrift::protocol::TCompactInputProtocol::new(
            std::io::Cursor::new(&bytes[start..bytes.len() - 8]),
            bytes.len(),
        ),
    )
    .unwrap()
}

#[test]
fn wire_legacy_only_int8_and_unsigned_or_int16_stay_outside_the_opt_in() {
    for annotation in ["(INT_8)", "(INTEGER(8,false))", "(INTEGER(16,true))"] {
        let bytes = raw_int32_fixture(annotation, &[7, 127], false);
        let wire = wire_footer(&bytes);
        if annotation == "(INT_8)" {
            assert!(
                wire.schema[1].logical_type.is_none(),
                "actual wire must be legacy-only"
            );
            assert_eq!(
                wire.schema[1].converted_type,
                Some(polars_parquet_format::ConvertedType::INT_8)
            );
        }
        let mut control = Control::default();
        let (range, dropped) = prepared(
            Source::whole(bytes),
            RangeLimits::bounded_columns(),
            &mut control,
        );
        if annotation == "(INT_8)" {
            assert!(
                range
                    .schema()
                    .column(0)
                    .self_type()
                    .get_basic_info()
                    .logical_type_ref()
                    .is_none(),
                "pinned metadata preserves the wire absence"
            );
        }
        let before = (arrow_handoffs(), arrow_batch_handoffs());
        assert!(matches!(
            range.reader_with_scalar_policy(
                &[0],
                2,
                RangeScalarPolicy::CheckedFlatSignedInt8,
                control.clone()
            ),
            Err(PhysicalError::Unsupported("selected-scalar-type"))
        ));
        assert_eq!((arrow_handoffs(), arrow_batch_handoffs()), before);
        assert_eq!(range.io_stats().column_chunk_requests, 0);
        drop(range);
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(control.held(), 0);
    }
}

#[test]
fn nested_signed8_remains_outside_the_flat_scalar_policy_before_delivery() {
    for schema in [
        "message fixture { REQUIRED GROUP nested { REQUIRED INT32 kind (INTEGER(8,true)); } }",
        "message fixture { REQUIRED GROUP values (LIST) { REPEATED GROUP list { OPTIONAL INT32 element (INTEGER(8,true)); } } }",
    ] {
        // These are selected-shape refusals; the List payload need never be decoded.
        let bytes = raw_int32_schema_fixture(schema, &[7, 127], false);
        let mut control = Control::default();
        let (range, dropped) = prepared(
            Source::whole(bytes),
            RangeLimits::bounded_columns(),
            &mut control,
        );
        let before = (arrow_handoffs(), arrow_batch_handoffs());
        assert!(matches!(
            range.reader_with_scalar_policy(
                &[0],
                2,
                RangeScalarPolicy::CheckedFlatSignedInt8,
                control.clone()
            ),
            Err(PhysicalError::Unsupported("signed-int8-flat-only"))
        ));
        assert_eq!((arrow_handoffs(), arrow_batch_handoffs()), before);
        assert_eq!(range.io_stats().column_chunk_requests, 0);
        drop(range);
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(control.held(), 0);
    }
}

fn rewrite_footer(bytes: &[u8], metadata: &polars_parquet_format::FileMetaData) -> Arc<[u8]> {
    let mut footer = Vec::new();
    metadata
        .write_to_out_protocol(&mut TCompactOutputProtocol::new(&mut footer))
        .unwrap();
    let mut output = bytes[..footer_start(bytes)].to_vec();
    output.extend_from_slice(&footer);
    output.extend_from_slice(&(footer.len() as u32).to_le_bytes());
    output.extend_from_slice(b"PAR1");
    output.into()
}

#[test]
fn actual_wire_logical_only_and_matching_dual_annotations_produce_the_same_int8() {
    let original = raw_int32_fixture("(INTEGER(8,true))", &[-128, 127], false);
    let mut logical_only = wire_footer(&original);
    assert!(logical_only.schema[1].logical_type.is_some());
    assert_eq!(
        logical_only.schema[1].converted_type,
        Some(polars_parquet_format::ConvertedType::INT_8)
    );
    logical_only.schema[1].converted_type = None;
    let logical_only = rewrite_footer(&original, &logical_only);
    assert!(
        wire_footer(&logical_only).schema[1]
            .converted_type
            .is_none()
    );
    for bytes in [original, logical_only] {
        let mut control = Control::default();
        let (range, _) = prepared(
            Source::whole(bytes),
            RangeLimits::bounded_columns(),
            &mut control,
        );
        let descriptor = range.schema().column(0);
        let info = descriptor.self_type().get_basic_info();
        assert!(
            matches!(info.logical_type_ref(), Some(parquet::basic::LogicalType::Integer(v)) if v.bit_width==8 && v.is_signed)
        );
        let mut reader = range
            .reader_with_scalar_policy(
                &[0],
                2,
                RangeScalarPolicy::CheckedFlatSignedInt8,
                control.clone(),
            )
            .unwrap();
        let batch = reader.next().unwrap().unwrap();
        assert_eq!(
            batch
                .batch()
                .column(0)
                .as_any()
                .downcast_ref::<Int8Array>()
                .unwrap()
                .values(),
            &[-128, 127]
        );
        drop(batch);
        assert!(reader.next().is_none());
        assert!(reader.is_complete());
        drop(reader);
        drop(range);
        assert_eq!(control.held(), 0);
    }
}

#[test]
fn conflicting_and_wrong_physical_annotations_fail_before_arrow_or_column_delivery() {
    let original = raw_int32_fixture("(INTEGER(8,true))", &[7, 127], false);
    for wrong_physical in [false, true] {
        let mut wire = wire_footer(&original);
        if wrong_physical {
            wire.schema[1].type_ = Some(polars_parquet_format::Type::INT64);
        } else {
            wire.schema[1].converted_type = Some(polars_parquet_format::ConvertedType::UINT_8);
        }
        let bytes = rewrite_footer(&original, &wire);
        let source = Source::whole(bytes);
        let trace = source.clone();
        let mut control = Control::default();
        let before = (arrow_handoffs(), arrow_batch_handoffs());
        assert!(prepare_ranges(source, (), RangeLimits::bounded_columns(), &mut control).is_err());
        assert_eq!(trace.column_calls(), 0);
        assert_eq!((arrow_handoffs(), arrow_batch_handoffs()), before);
        assert_eq!(control.held(), 0);
    }
}

#[test]
fn original_borrowed_and_captured_readers_keep_rejecting_signed8() {
    let bytes = signed8_fixture(&[-128, 127], true);
    let mut control = Control::default();
    let before = (arrow_handoffs(), arrow_batch_handoffs());
    let borrowed =
        crate::physical::prepare(&bytes, PhysicalLimits::default(), &mut control).unwrap();
    let mut visits = 0;
    assert!(matches!(
        borrowed.visit_batches(&[0], 2, &mut control, |_, _| {
            visits += 1;
            Ok(())
        }),
        Err(PhysicalError::Unsupported("selected-scalar-type"))
    ));
    assert_eq!(visits, 0);
    drop(borrowed);
    assert_eq!(control.held(), 0);
    let owned = prepare_owned(bytes, (), PhysicalLimits::default(), &mut control).unwrap();
    assert!(matches!(
        owned.reader(&[0], 2, control.clone()),
        Err(PhysicalError::Unsupported("selected-scalar-type"))
    ));
    drop(owned);
    assert_eq!((arrow_handoffs(), arrow_batch_handoffs()), before);
    assert_eq!(control.held(), 0);
}

#[test]
fn valid_dictionary_and_nullable_signed8_preserve_values_nulls_and_real_eof() {
    use arrow_array::Array;
    let schema = Arc::new(
        parse_message_type("message fixture { OPTIONAL INT32 kind (INTEGER(8,true)); }").unwrap(),
    );
    let properties = Arc::new(
        WriterProperties::builder()
            .set_dictionary_enabled(true)
            .set_statistics_enabled(EnabledStatistics::None)
            .build(),
    );
    let mut bytes = Vec::new();
    let mut writer = SerializedFileWriter::new(&mut bytes, schema, properties).unwrap();
    let mut group = writer.next_row_group().unwrap();
    let mut column = group.next_column().unwrap().unwrap();
    column
        .typed::<Int32Type>()
        .write_batch(&[-128, 127], Some(&[1, 0, 1, 0]), None)
        .unwrap();
    column.close().unwrap();
    group.close().unwrap();
    writer.close().unwrap();
    let mut control = Control::default();
    let (range, _) = prepared(
        Source::whole(bytes.into()),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let mut reader = range
        .reader_with_scalar_policy(
            &[0],
            4,
            RangeScalarPolicy::CheckedFlatSignedInt8,
            control.clone(),
        )
        .unwrap();
    let batch = reader.next().unwrap().unwrap();
    let array = batch
        .batch()
        .column(0)
        .as_any()
        .downcast_ref::<Int8Array>()
        .unwrap();
    assert_eq!(
        array.iter().collect::<Vec<_>>(),
        [Some(-128), None, Some(127), None]
    );
    assert_eq!(array.null_count(), 2);
    let sliced = array.slice(1, 3);
    assert_eq!(sliced.iter().collect::<Vec<_>>(), [None, Some(127), None]);
    drop(sliced);
    drop(batch);
    assert!(reader.next().is_none());
    assert!(reader.is_complete());
    drop(reader);
    drop(range);
    assert_eq!(control.held(), 0);
}

#[test]
fn every_observed_signed8_checkpoint_preserves_original_cancellation_and_drains() {
    let values = vec![127; 2048];
    let bytes = signed8_fixture(&values, false);
    let mut complete = Control::default();
    let (range, _) = prepared(
        Source::whole(Arc::clone(&bytes)),
        RangeLimits::bounded_columns(),
        &mut complete,
    );
    let mut reader = range
        .reader_with_scalar_policy(
            &[0],
            256,
            RangeScalarPolicy::CheckedFlatSignedInt8,
            complete.clone(),
        )
        .unwrap();
    for batch in reader.by_ref() {
        drop(batch.unwrap());
    }
    assert!(reader.is_complete());
    drop(reader);
    drop(range);
    let count = complete.checks();
    assert_eq!(complete.held(), 0);
    for ordinal in 0..count {
        let source = Source::whole(Arc::clone(&bytes));
        let mut control = Control::default();
        control.0.lock().unwrap().cancel_at = Some(ordinal);
        let owner = control.reserve(source.stored_bytes() as u64).unwrap();
        let outcome = prepare_ranges(source, owner, RangeLimits::bounded_columns(), &mut control);
        let failure = match outcome {
            Err(error) => Some(error),
            Ok(range) => match range.reader_with_scalar_policy(
                &[0],
                256,
                RangeScalarPolicy::CheckedFlatSignedInt8,
                control.clone(),
            ) {
                Err(error) => Some(error),
                Ok(mut reader) => {
                    let mut failure = None;
                    for batch in reader.by_ref() {
                        match batch {
                            Ok(batch) => drop(batch),
                            Err(error) => {
                                failure = Some(error);
                                break;
                            }
                        }
                    }
                    failure
                }
            },
        };
        assert!(
            matches!(
                failure,
                Some(PhysicalError::Interrupted("original range checkpoint"))
            ),
            "checkpoint {ordinal}"
        );
        assert_eq!(control.held(), 0, "checkpoint {ordinal}");
    }
}

#[test]
fn exact_output_grant_accepts_and_one_less_preserves_retained_batch_before_arrow() {
    for one_less in [false, true] {
        let bytes = signed8_fixture(&[-128, 0, 127], false);
        let mut control = Control::default();
        let (range, _) = prepared(
            Source::whole(bytes),
            RangeLimits::bounded_columns(),
            &mut control,
        );
        let mut reader = range
            .reader_with_scalar_policy(
                &[0],
                1,
                RangeScalarPolicy::CheckedFlatSignedInt8,
                control.clone(),
            )
            .unwrap();
        let first = reader.next().unwrap().unwrap();
        assert_eq!(first.batch().num_rows(), 1);
        {
            let mut ledger = control.0.lock().unwrap();
            assert!(ledger.last_reservation > 0);
            ledger.limit = Some(ledger.held + ledger.last_reservation - u64::from(one_less));
        }
        let before = arrow_batch_handoffs();
        let next = reader.next().unwrap();
        if one_less {
            assert!(matches!(
                next,
                Err(PhysicalError::Interrupted("range shared limit"))
            ));
            assert_eq!(arrow_batch_handoffs(), before);
            assert!(!reader.is_complete());
        } else {
            drop(next.unwrap());
            assert_eq!(arrow_batch_handoffs(), before + 1);
        }
        assert_eq!(
            first
                .batch()
                .column(0)
                .as_any()
                .downcast_ref::<Int8Array>()
                .unwrap()
                .values(),
            &[-128]
        );
        drop(reader);
        drop(range);
        assert!(control.held() > 0);
        drop(first);
        assert_eq!(control.held(), 0);
    }
}

#[test]
fn signed8_original_lease_outlives_reader_until_last_scalar_buffer_alias() {
    let bytes = signed8_fixture(&[-128, 127], false);
    let mut control = Control::default();
    let (range, dropped) = prepared(
        Source::whole(bytes),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let weak = Arc::downgrade(&range.inner);
    let mut reader = range
        .reader_with_scalar_policy(
            &[0],
            1,
            RangeScalarPolicy::CheckedFlatSignedInt8,
            control.clone(),
        )
        .unwrap();
    let (batch, row, lease) = reader.next().unwrap().unwrap().into_parts();
    assert_eq!(row, 0);
    let alias = batch
        .column(0)
        .as_any()
        .downcast_ref::<Int8Array>()
        .unwrap()
        .values()
        .clone();
    drop(batch);
    drop(reader);
    drop(range);
    assert!(!dropped.load(Ordering::Acquire));
    assert!(weak.upgrade().is_some());
    assert_eq!(alias.as_ref(), &[-128]);
    drop(alias);
    assert!(control.held() > 0);
    drop(lease);
    assert!(weak.upgrade().is_none());
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(control.held(), 0);
}

#[test]
fn signed8_allocator_peak_covers_int32_narrowing_and_retained_cross_group_outputs() {
    let first: Vec<i32> = (-128..0).collect();
    let second: Vec<i32> = (0..128).collect();
    let source = Source::whole(signed8_groups_fixture(&[&first, &second], true));
    let outside_source = source.clone();
    let mut control = Control::default();
    let ledger_limit =
        PhysicalLimits::default().max_working_bytes + source.stored_bytes() as u64 + 4096;
    control.0.lock().unwrap().limit = Some(ledger_limit);
    let dropped = Arc::new(AtomicBool::new(false));
    let outside_drop = Arc::clone(&dropped);
    let source_permit = control.reserve(source.stored_bytes() as u64).unwrap();
    let ((), allocations) = crate::adversarial::count_allocations(|| {
        let owner = SourceOwner {
            _permit: source_permit,
            dropped,
        };
        let range =
            prepare_ranges(source, owner, RangeLimits::bounded_columns(), &mut control).unwrap();
        let mut reader = range
            .reader_with_scalar_policy(
                &[0],
                64,
                RangeScalarPolicy::CheckedFlatSignedInt8,
                control.clone(),
            )
            .unwrap();
        let caller = control
            .reserve(
                (4 * size_of::<RangePhysicalBatch<Source, Permit, Permit, SourceOwner>>()) as u64,
            )
            .unwrap();
        let mut held = Vec::new();
        held.try_reserve_exact(4).unwrap();
        assert_eq!(held.capacity(), 4);
        for batch in reader.by_ref() {
            held.push(batch.unwrap());
        }
        assert_eq!(held.len(), 4);
        assert!(reader.is_complete());
        assert!(
            reader.stats().peak_working_bytes_upper_bound
                <= PhysicalLimits::default().max_working_bytes
        );
        drop(reader);
        drop(range);
        assert!(!outside_drop.load(Ordering::Acquire));
        drop(held);
        drop(caller);
        assert!(outside_drop.load(Ordering::Acquire));
        assert_eq!(control.held(), 0);
    });
    let paid = control.0.lock().unwrap().peak;
    assert!(paid <= ledger_limit);
    assert!(allocations.calls > 0);
    assert!(
        allocations.peak_requested_bytes as u64 <= paid,
        "allocator {allocations:?}; paid {paid}"
    );
    assert_eq!(allocations.live_requested_bytes, 0, "{allocations:?}");
    assert_eq!(
        allocations.unmatched_deallocation_bytes, 0,
        "{allocations:?}"
    );
    assert!(!outside_source.trace().is_empty());
}

#[test]
fn eight_official_java_pk_files_preserve_all_fourteen_physical_rows_and_hidden_int8() {
    use arrow_array::{Array, Int32Array, StringArray};
    // Literal observations from the independent official Java oracle; no Rust
    // decoder produces these expected rows. These are physical file rows only.
    type Expected = (i32, i64, i8, i32, Option<&'static str>);
    let cases: &[(&[u8], &[Expected])] = &[
        (
            include_bytes!(
                "../../../../test-data/paimon-standard-v1/pk_dv/bucket-0/data-22d8b69c-5a16-4db2-8cc6-3f4d59dd2091-0.parquet"
            ),
            &[(3, 5, 3, 3, Some("c"))],
        ),
        (
            include_bytes!(
                "../../../../test-data/paimon-standard-v1/pk_dv/bucket-0/data-26d31af8-e965-4d68-bff4-333a4e162f06-0.parquet"
            ),
            &[(2, 3, 0, 2, Some("b2")), (4, 4, 0, 4, Some("d"))],
        ),
        (
            include_bytes!(
                "../../../../test-data/paimon-standard-v1/pk_dv/bucket-0/data-3e54213d-7e04-4faf-b534-5dfd3821d23b-0.parquet"
            ),
            &[(3, 5, 0, 3, Some("c2"))],
        ),
        (
            include_bytes!(
                "../../../../test-data/paimon-standard-v1/pk_dv/bucket-0/data-a664373c-7ddc-4316-9b3b-10b960ce47bf-0.parquet"
            ),
            &[
                (1, 0, 0, 1, Some("a")),
                (2, 1, 0, 2, Some("b")),
                (3, 2, 0, 3, Some("c")),
            ],
        ),
        (
            include_bytes!(
                "../../../../test-data/paimon-standard-v1/pk_mor/bucket-0/data-1ac99d44-5638-4857-ab66-de695b0bfa05-0.parquet"
            ),
            &[(3, 5, 3, 3, Some("c"))],
        ),
        (
            include_bytes!(
                "../../../../test-data/paimon-standard-v1/pk_mor/bucket-0/data-3e28b0e7-e1e9-445b-945b-6ebe07106368-0.parquet"
            ),
            &[(3, 6, 0, 3, Some("c2"))],
        ),
        (
            include_bytes!(
                "../../../../test-data/paimon-standard-v1/pk_mor/bucket-0/data-8b4ebba4-1b8e-462b-9e8e-f6fd9be45eca-0.parquet"
            ),
            &[
                (1, 0, 0, 1, Some("a")),
                (2, 1, 0, 2, Some("b")),
                (3, 2, 0, 3, Some("c")),
            ],
        ),
        (
            include_bytes!(
                "../../../../test-data/paimon-standard-v1/pk_mor/bucket-0/data-e22d8e90-96bc-4ad5-8f77-68f78c8394af-0.parquet"
            ),
            &[(2, 3, 0, 2, Some("b2")), (4, 4, 0, 4, Some("d"))],
        ),
    ];
    let mut observed = 0;
    for (input, expected) in cases {
        let mut control = Control::default();
        let (range, dropped) = prepared(
            Source::whole(Arc::from(*input)),
            RangeLimits::bounded_columns(),
            &mut control,
        );
        assert_eq!(
            range.schema().column(2).self_type().get_basic_info().id(),
            2147483645
        );
        assert!(matches!(
            range.reader(&[2], 2, control.clone()),
            Err(PhysicalError::Unsupported("selected-scalar-type"))
        ));
        for _ in 0..2 {
            let mut reader = range
                .reader_with_scalar_policy(
                    &[0, 1, 2, 3, 4],
                    2,
                    RangeScalarPolicy::CheckedFlatSignedInt8,
                    control.clone(),
                )
                .unwrap();
            let mut actual = Vec::new();
            for batch in reader.by_ref() {
                let batch = batch.unwrap();
                assert_eq!(batch.first_physical_row(), actual.len() as u64);
                let batch = batch.batch();
                let key = batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int32Array>()
                    .unwrap();
                let sequence = batch
                    .column(1)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap();
                let kind = batch
                    .column(2)
                    .as_any()
                    .downcast_ref::<Int8Array>()
                    .expect("official hidden kind is Arrow Int8");
                let id = batch
                    .column(3)
                    .as_any()
                    .downcast_ref::<Int32Array>()
                    .unwrap();
                let value = batch
                    .column(4)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap();
                for row in 0..batch.num_rows() {
                    actual.push((
                        key.value(row),
                        sequence.value(row),
                        kind.value(row),
                        id.value(row),
                        if value.is_null(row) {
                            None
                        } else {
                            Some(value.value(row).to_owned())
                        },
                    ));
                }
            }
            assert!(reader.is_complete());
            assert_eq!(reader.stats().rows, expected.len());
            assert_eq!(actual.len(), expected.len());
            for (actual, expected) in actual.iter().zip(*expected) {
                assert_eq!(
                    (actual.0, actual.1, actual.2, actual.3, actual.4.as_deref()),
                    *expected
                );
            }
        }
        observed += expected.len();
        drop(range);
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(control.held(), 0);
    }
    assert_eq!(observed, 14);
}
