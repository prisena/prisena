//! Independent end-to-end checks for the physical helper. Only locally written
//! or immutable inventoried fixture bytes reach the reference reader.
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use arrow_array::{Array, BooleanArray, Int64Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::ArrowWriter;
use parquet::basic::{Compression, Encoding};
use parquet::file::properties::{EnabledStatistics, WriterProperties, WriterVersion};
use parquet::schema::types::ColumnPath;

use crate::adversarial::count_allocations;
use crate::physical::{PhysicalControl, PhysicalError, PhysicalLimits, prepare};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stop {
    Checkpoint(usize),
    Budget,
    Visitor,
}
impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
#[derive(Default)]
struct Ledger {
    live: AtomicU64,
    peak: AtomicU64,
}
struct Permit {
    ledger: Arc<Ledger>,
    bytes: u64,
}
impl Drop for Permit {
    fn drop(&mut self) {
        let before = self.ledger.live.fetch_sub(self.bytes, Ordering::SeqCst);
        assert!(before >= self.bytes, "reservation released twice");
    }
}
struct Control {
    ledger: Arc<Ledger>,
    limit: u64,
    checks: usize,
    fail_at: Option<usize>,
}
impl Control {
    fn new() -> Self {
        Self {
            ledger: Arc::default(),
            limit: PhysicalLimits::default().max_working_bytes,
            checks: 0,
            fail_at: None,
        }
    }
    fn assert_drained(&self) {
        assert_eq!(self.ledger.live.load(Ordering::SeqCst), 0);
    }
}
impl PhysicalControl for Control {
    type Error = Stop;
    type Permit = Permit;

    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        let ordinal = self.checks;
        self.checks += 1;
        if self.fail_at == Some(ordinal) {
            return Err(Stop::Checkpoint(ordinal));
        }
        Ok(())
    }

    fn reserve(&mut self, bytes: u64) -> Result<Self::Permit, Self::Error> {
        let before = self.ledger.live.load(Ordering::SeqCst);
        let after = before.checked_add(bytes).ok_or(Stop::Budget)?;
        if after > self.limit {
            return Err(Stop::Budget);
        }
        self.ledger.live.store(after, Ordering::SeqCst);
        self.ledger.peak.fetch_max(after, Ordering::SeqCst);
        Ok(Permit {
            ledger: Arc::clone(&self.ledger),
            bytes,
        })
    }
}

fn flat_fixture(codec: Compression, dictionary: bool, version: WriterVersion) -> Vec<u8> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, false),
        Field::new("label", DataType::Utf8, true),
        Field::new("active", DataType::Boolean, false),
    ]));
    let batch = RecordBatch::try_new(
        Arc::clone(&schema),
        vec![
            Arc::new(Int64Array::from(vec![1, 2, 3, 4])),
            Arc::new(StringArray::from(vec![
                Some("alpha"),
                None,
                Some("βeta"),
                Some("gamma"),
            ])),
            Arc::new(BooleanArray::from(vec![true, false, true, true])),
        ],
    )
    .unwrap();
    let properties = WriterProperties::builder()
        .set_compression(codec)
        // Select the admitted PLAIN fallback explicitly. A V2 writer otherwise
        // chooses DELTA encodings when dictionary encoding is disabled.
        .set_column_encoding(ColumnPath::from("id"), Encoding::PLAIN)
        .set_column_encoding(ColumnPath::from("label"), Encoding::PLAIN)
        .set_dictionary_enabled(dictionary)
        .set_writer_version(version)
        .set_statistics_enabled(EnabledStatistics::None)
        .set_max_row_group_row_count(Some(2))
        .set_data_page_row_count_limit(2)
        .set_write_batch_size(1)
        .build();
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new(&mut bytes, schema, Some(properties)).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    bytes
}

#[test]
fn flat_v1_v2_plain_and_dictionary_rows_match_independent_expected_values() {
    for codec in [Compression::UNCOMPRESSED, Compression::SNAPPY] {
        for dictionary in [false, true] {
            for version in [WriterVersion::PARQUET_1_0, WriterVersion::PARQUET_2_0] {
                let bytes = flat_fixture(codec, dictionary, version);
                let mut control = Control::new();
                let prepared = prepare(&bytes, PhysicalLimits::default(), &mut control).unwrap();
                assert_eq!(prepared.schema().num_columns(), 3);
                let mut row_ordinal = 0;
                let stats = prepared
                    .visit_batches(&[0, 1, 2], 2, &mut control, |batch, _| {
                        let ids = batch
                            .column(0)
                            .as_any()
                            .downcast_ref::<Int64Array>()
                            .unwrap();
                        let labels = batch
                            .column(1)
                            .as_any()
                            .downcast_ref::<StringArray>()
                            .unwrap();
                        let active = batch
                            .column(2)
                            .as_any()
                            .downcast_ref::<BooleanArray>()
                            .unwrap();
                        for row in 0..batch.num_rows() {
                            let expected_labels =
                                [Some("alpha"), None, Some("βeta"), Some("gamma")];
                            assert_eq!(ids.value(row), row_ordinal as i64 + 1);
                            assert_eq!(
                                (!labels.is_null(row)).then(|| labels.value(row)),
                                expected_labels[row_ordinal]
                            );
                            assert_eq!(active.value(row), [true, false, true, true][row_ordinal]);
                            row_ordinal += 1;
                        }
                        Ok(())
                    })
                    .unwrap();
                assert_eq!(row_ordinal, 4);
                assert_eq!(stats.rows, 4);
                assert_eq!(stats.row_groups, 2);
                assert!(stats.pages > 0);
                assert!(
                    stats.peak_working_bytes_upper_bound
                        <= PhysicalLimits::default().max_working_bytes
                );
                drop(prepared);
                control.assert_drained();
            }
        }
    }
}

#[test]
fn immutable_checkpoint_and_sidecars_match_the_trusted_published_reader() {
    use bytes::Bytes;
    use parquet::arrow::ProjectionMask;
    use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;

    // These exact P1-inventoried bytes are trusted inputs to the reference
    // materializer. Mutated/handwritten hostile inputs never reach it.
    let fixtures: [(&'static [u8], usize); 3] = [
        (
            include_bytes!(
                "../../../spikes/delta-plugin-reintroduction/fixtures/simple_table_with_checkpoint/_delta_log/00000000000000000010.checkpoint.parquet"
            ),
            13,
        ),
        (
            include_bytes!(
                "../../../spikes/delta-plugin-reintroduction/fixtures/checkpoint-v2-table/_delta_log/_sidecars/00000000000000000006.checkpoint.0000000001.0000000001.1a1516f4-8a39-48f0-9ccd-cc3790d824c7.parquet"
            ),
            5,
        ),
        (
            include_bytes!(
                "../../../spikes/delta-plugin-reintroduction/fixtures/checkpoint-v2-table/_delta_log/_sidecars/00000000000000000008.checkpoint.0000000001.0000000001.d55fb2cb-b8d3-4362-8572-c52142a9da1f.parquet"
            ),
            7,
        ),
    ];
    for (source, expected_rows) in fixtures {
        let mut control = Control::new();
        let prepared = prepare(source, PhysicalLimits::default(), &mut control).unwrap();
        let selected = prepared
            .schema()
            .columns()
            .iter()
            .enumerate()
            .filter(|(_, column)| {
                !column
                    .path()
                    .parts()
                    .iter()
                    .any(|part| part == "stats_parsed" || part == "partitionValues_parsed")
            })
            .map(|(ordinal, _)| ordinal)
            .collect::<Vec<_>>();
        let reference =
            ParquetRecordBatchReaderBuilder::try_new(Bytes::from_static(source)).unwrap();
        assert_eq!(
            prepared.schema().num_columns(),
            reference.parquet_schema().num_columns()
        );
        for (actual, trusted) in prepared
            .schema()
            .columns()
            .iter()
            .zip(reference.parquet_schema().columns())
        {
            assert_eq!(actual.path(), trusted.path());
            assert_eq!(actual.physical_type(), trusted.physical_type());
        }
        let projection = ProjectionMask::leaves(reference.parquet_schema(), selected.clone());
        let reference = reference
            .with_projection(projection)
            .build()
            .unwrap()
            .map(Result::unwrap)
            .collect::<Vec<_>>();
        assert_eq!(
            reference.iter().map(RecordBatch::num_rows).sum::<usize>(),
            expected_rows
        );
        let mut reference_batch = 0;
        let mut reference_row = 0;
        let mut observed = 0;
        let stats = prepared
            .visit_batches(&selected, 2, &mut control, |actual, _| {
                for row in 0..actual.num_rows() {
                    while reference_row == reference[reference_batch].num_rows() {
                        reference_batch += 1;
                        reference_row = 0;
                    }
                    let trusted = &reference[reference_batch];
                    assert_eq!(actual.num_columns(), trusted.num_columns());
                    for column in 0..actual.num_columns() {
                        // Temporary slices die inside the visitor. No cloned
                        // Arrow buffer escapes its covering reader reservation.
                        assert_eq!(
                            actual.column(column).slice(row, 1).to_data(),
                            trusted.column(column).slice(reference_row, 1).to_data(),
                            "physical column {column}, logical row {observed}"
                        );
                    }
                    reference_row += 1;
                    observed += 1;
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(observed, expected_rows);
        assert_eq!(stats.rows, expected_rows);
        assert!(stats.physical_values >= stats.rows);
        drop(prepared);
        control.assert_drained();
    }
}

#[test]
fn every_observed_checkpoint_preserves_the_original_stop_and_releases_permits() {
    let bytes = flat_fixture(Compression::SNAPPY, true, WriterVersion::PARQUET_2_0);
    let mut baseline = Control::new();
    {
        let prepared = prepare(&bytes, PhysicalLimits::default(), &mut baseline).unwrap();
        prepared
            .visit_batches(&[0, 1, 2], 2, &mut baseline, |_, _| Ok(()))
            .unwrap();
    }
    baseline.assert_drained();
    assert!(baseline.checks > 5);
    for fail_at in 0..baseline.checks {
        let mut control = Control::new();
        control.fail_at = Some(fail_at);
        let result = (|| {
            let prepared = prepare(&bytes, PhysicalLimits::default(), &mut control)?;
            prepared.visit_batches(&[0, 1, 2], 2, &mut control, |_, _| Ok(()))?;
            Ok::<_, PhysicalError<Stop>>(())
        })();
        assert_eq!(
            result.unwrap_err().into_interrupted(),
            Some(Stop::Checkpoint(fail_at)),
            "checkpoint {fail_at}"
        );
        control.assert_drained();
    }
}

#[test]
fn a_visitor_failure_stops_after_one_batch_and_releases_all_new_owners() {
    let bytes = flat_fixture(Compression::SNAPPY, true, WriterVersion::PARQUET_1_0);
    let mut control = Control::new();
    let mut visits = 0;
    let result = (|| {
        let prepared = prepare(&bytes, PhysicalLimits::default(), &mut control)?;
        prepared.visit_batches(&[0, 1, 2], 1, &mut control, |_, _| {
            visits += 1;
            Err(Stop::Visitor)
        })?;
        Ok::<_, PhysicalError<Stop>>(())
    })();
    assert_eq!(result.unwrap_err().into_interrupted(), Some(Stop::Visitor));
    assert_eq!(visits, 1);
    control.assert_drained();
}

#[test]
fn shared_ledger_refusal_precedes_the_first_helper_heap_request() {
    let bytes = flat_fixture(Compression::UNCOMPRESSED, false, WriterVersion::PARQUET_1_0);
    let mut control = Control::new();
    control.limit = 0;
    let (result, allocations) =
        count_allocations(|| prepare(&bytes, PhysicalLimits::default(), &mut control).map(drop));
    assert_eq!(result.unwrap_err().into_interrupted(), Some(Stop::Budget));
    assert_eq!(allocations.calls, 0, "{allocations:?}");
    control.assert_drained();
}

#[test]
fn independent_allocator_peak_fits_the_overlapping_working_reservations() {
    let bytes = flat_fixture(Compression::SNAPPY, true, WriterVersion::PARQUET_2_0);
    let mut control = Control::new();
    let (result, allocations) = count_allocations(|| {
        let prepared = prepare(&bytes, PhysicalLimits::default(), &mut control)?;
        let stats = prepared.visit_batches(&[0, 1, 2], 2, &mut control, |_, _| Ok(()))?;
        assert_eq!(stats.rows, 4);
        drop(prepared);
        Ok::<_, PhysicalError<Stop>>(())
    });
    result.unwrap();
    let peak_reservation = control.ledger.peak.load(Ordering::SeqCst);
    assert!(allocations.calls > 0);
    assert!(allocations.peak_requested_bytes > 0);
    assert!(
        allocations.peak_requested_bytes as u64 <= peak_reservation,
        "allocator {allocations:?}; peak reservation {peak_reservation}"
    );
    assert_eq!(allocations.live_requested_bytes, 0, "{allocations:?}");
    assert_eq!(
        allocations.unmatched_deallocation_bytes, 0,
        "{allocations:?}"
    );
    control.assert_drained();
}

#[test]
fn invalid_projection_and_widened_limits_refuse_without_leaking_prepared_storage() {
    let bytes = flat_fixture(Compression::UNCOMPRESSED, false, WriterVersion::PARQUET_2_0);
    for selection in [&[3][..], &[0, 0][..]] {
        let mut control = Control::new();
        let prepared = prepare(&bytes, PhysicalLimits::default(), &mut control).unwrap();
        assert!(
            prepared
                .visit_batches(selection, 2, &mut control, |_, _| Ok(()))
                .is_err()
        );
        drop(prepared);
        control.assert_drained();
    }
    let mut control = Control::new();
    let mut wider = PhysicalLimits::default();
    wider.max_file_bytes += 1;
    assert!(prepare(&bytes, wider, &mut control).is_err());
    control.assert_drained();
}

fn nested_fixture() -> Vec<u8> {
    use arrow_array::builder::{ListBuilder, MapBuilder, MapFieldNames, StringBuilder};

    let mut maps = MapBuilder::new(
        Some(MapFieldNames {
            entry: "key_value".into(),
            key: "key".into(),
            value: "value".into(),
        }),
        StringBuilder::new(),
        StringBuilder::new(),
    );
    maps.append(false).unwrap();
    maps.append(true).unwrap();
    maps.keys().append_value("a");
    maps.values().append_value("one");
    maps.keys().append_value("b");
    maps.values().append_null();
    maps.append(true).unwrap();
    maps.keys().append_value("unicode");
    maps.values().append_value("三");
    maps.append(true).unwrap();
    let maps = maps.finish();

    let mut lists = ListBuilder::new(StringBuilder::new()).with_field(Arc::new(Field::new(
        "element",
        DataType::Utf8,
        true,
    )));
    lists.append(false);
    lists.append(true);
    lists.values().append_value("x");
    lists.values().append_null();
    lists.values().append_value("z");
    lists.append(true);
    lists.values().append_null();
    lists.append(true);
    let lists = lists.finish();

    let schema = Arc::new(Schema::new(vec![
        Field::new("tags", maps.data_type().clone(), true),
        Field::new("items", lists.data_type().clone(), true),
    ]));
    let batch =
        RecordBatch::try_new(Arc::clone(&schema), vec![Arc::new(maps), Arc::new(lists)]).unwrap();
    let mut bytes = Vec::new();
    let props = WriterProperties::builder()
        .set_compression(Compression::SNAPPY)
        .set_dictionary_enabled(true)
        .set_writer_version(WriterVersion::PARQUET_2_0)
        .set_statistics_enabled(EnabledStatistics::None)
        .set_max_row_group_row_count(Some(2))
        .set_data_page_row_count_limit(2)
        .set_write_batch_size(1)
        .build();
    let mut writer = ArrowWriter::try_new(&mut bytes, schema, Some(props)).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    bytes
}

#[test]
fn canonical_maps_and_lists_keep_null_empty_and_nullable_entries_distinct() {
    use arrow_array::{ListArray, MapArray};
    let bytes = nested_fixture();
    let mut control = Control::new();
    let prepared = prepare(&bytes, PhysicalLimits::default(), &mut control).unwrap();
    assert_eq!(prepared.schema().num_columns(), 3);
    let mut ordinal = 0;
    let stats = prepared
        .visit_batches(&[0, 1, 2], 2, &mut control, |batch, _| {
            let maps = batch.column(0).as_any().downcast_ref::<MapArray>().unwrap();
            let lists = batch
                .column(1)
                .as_any()
                .downcast_ref::<ListArray>()
                .unwrap();
            for row in 0..batch.num_rows() {
                match ordinal {
                    0 => {
                        assert!(maps.is_null(row));
                        assert!(lists.is_null(row));
                    }
                    1 => {
                        assert!(!maps.is_null(row));
                        assert!(!lists.is_null(row));
                        assert_eq!(maps.value_length(row), 0);
                        assert_eq!(lists.value(row).len(), 0);
                    }
                    2 => {
                        let entries = maps.value(row);
                        assert_eq!(entries.len(), 2);
                        let keys = entries
                            .column(0)
                            .as_any()
                            .downcast_ref::<StringArray>()
                            .unwrap();
                        let values = entries
                            .column(1)
                            .as_any()
                            .downcast_ref::<StringArray>()
                            .unwrap();
                        assert_eq!(keys.value(0), "a");
                        assert_eq!(keys.value(1), "b");
                        assert_eq!(values.value(0), "one");
                        assert!(values.is_null(1));
                        let items = lists.value(row);
                        let items = items.as_any().downcast_ref::<StringArray>().unwrap();
                        assert_eq!(items.len(), 3);
                        assert_eq!(items.value(0), "x");
                        assert!(items.is_null(1));
                        assert_eq!(items.value(2), "z");
                    }
                    3 => {
                        let entries = maps.value(row);
                        let keys = entries
                            .column(0)
                            .as_any()
                            .downcast_ref::<StringArray>()
                            .unwrap();
                        let values = entries
                            .column(1)
                            .as_any()
                            .downcast_ref::<StringArray>()
                            .unwrap();
                        assert_eq!(keys.value(0), "unicode");
                        assert_eq!(values.value(0), "三");
                        let items = lists.value(row);
                        assert_eq!(items.len(), 1);
                        assert!(items.is_null(0));
                    }
                    _ => panic!("unexpected extra nested row"),
                }
                ordinal += 1;
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(ordinal, 4);
    assert_eq!(stats.rows, 4);
    // A partial MAP projection cannot establish the key/value alignment guard.
    assert!(
        prepared
            .visit_batches(&[0], 2, &mut control, |_, _| Ok(()))
            .is_err()
    );
    drop(prepared);
    control.assert_drained();
}

#[test]
fn a_selected_unadmitted_codec_refuses_and_keeps_no_reader_reservations() {
    let bytes = flat_fixture(
        Compression::GZIP(Default::default()),
        false,
        WriterVersion::PARQUET_1_0,
    );
    let mut control = Control::new();
    let prepared = prepare(&bytes, PhysicalLimits::default(), &mut control).unwrap();
    let error = prepared
        .visit_batches(&[0, 1, 2], 2, &mut control, |_, _| Ok(()))
        .unwrap_err();
    assert!(matches!(error, PhysicalError::Unsupported(_)), "{error:?}");
    drop(prepared);
    control.assert_drained();
}

#[test]
fn cumulative_page_and_expansion_limits_do_not_restart_at_row_group_boundaries() {
    let bytes = flat_fixture(Compression::SNAPPY, true, WriterVersion::PARQUET_2_0);
    let mut baseline = Control::new();
    let decoded_total;
    {
        let prepared = prepare(&bytes, PhysicalLimits::default(), &mut baseline).unwrap();
        let stats = prepared
            .visit_batches(&[0, 1, 2], 2, &mut baseline, |_, _| Ok(()))
            .unwrap();
        // Each of two row groups has id/label dictionary+data and bool data.
        assert_eq!(stats.pages, 10);
        assert_eq!(stats.expanded_binary_bytes, 15);
        decoded_total = usize::try_from(stats.decoded_bytes).unwrap();
        assert!(decoded_total > 15);
    }
    baseline.assert_drained();
    let page_limit = PhysicalLimits {
        max_pages: 9,
        ..PhysicalLimits::default()
    };
    let expansion_limit = PhysicalLimits {
        max_expanded_binary_bytes: 14,
        ..PhysicalLimits::default()
    };
    let decoded_limit = PhysicalLimits {
        max_decoded_bytes: decoded_total - 1,
        ..PhysicalLimits::default()
    };
    for limits in [page_limit, expansion_limit, decoded_limit] {
        let mut control = Control::new();
        let prepared = prepare(&bytes, limits, &mut control).unwrap();
        let mut delivered = 0;
        let error = prepared
            .visit_batches(&[0, 1, 2], 2, &mut control, |batch, _| {
                delivered += batch.num_rows();
                Ok(())
            })
            .unwrap_err();
        assert!(matches!(error, PhysicalError::Limit(_)), "{error:?}");
        // The complete first group fits each bound; their cumulative total
        // does not. No second group may be delivered as a success.
        assert_eq!(delivered, 2);
        drop(prepared);
        control.assert_drained();
    }
    let exact = PhysicalLimits {
        max_decoded_bytes: decoded_total,
        ..PhysicalLimits::default()
    };
    let mut control = Control::new();
    let prepared = prepare(&bytes, exact, &mut control).unwrap();
    assert_eq!(
        prepared
            .visit_batches(&[0, 1, 2], 2, &mut control, |_, _| Ok(()))
            .unwrap()
            .decoded_bytes,
        decoded_total as u64
    );
    drop(prepared);
    control.assert_drained();
}

fn repeated_dictionary_fixture() -> Vec<u8> {
    let schema = Arc::new(Schema::new(vec![Field::new(
        "label",
        DataType::Utf8,
        false,
    )]));
    let value = "β".repeat(16 * 1024); // 32 KiB UTF-8 scalar, referenced 64 times.
    let labels = StringArray::from_iter_values(std::iter::repeat_n(value.as_str(), 64));
    let batch = RecordBatch::try_new(Arc::clone(&schema), vec![Arc::new(labels)]).unwrap();
    let mut bytes = Vec::new();
    let properties = WriterProperties::builder()
        .set_compression(Compression::SNAPPY)
        .set_dictionary_enabled(true)
        .set_writer_version(WriterVersion::PARQUET_1_0)
        .set_statistics_enabled(EnabledStatistics::None)
        .build();
    let mut writer = ArrowWriter::try_new(&mut bytes, schema, Some(properties)).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    bytes
}

#[test]
fn dictionary_amplification_is_reserved_before_arrow_and_refuses_one_smaller_output() {
    let bytes = repeated_dictionary_fixture();
    assert!(bytes.len() < 16 * 1024);
    let expanded = 64 * 32 * 1024;
    let mut control = Control::new();
    let (result, allocations) = count_allocations(|| {
        let prepared = prepare(&bytes, PhysicalLimits::default(), &mut control)?;
        let stats = prepared.visit_batches(&[0], 64, &mut control, |batch, _| {
            let labels = batch
                .column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            for row in 0..batch.num_rows() {
                assert!(!labels.is_null(row));
                assert_eq!(labels.value(row).len(), 32 * 1024);
            }
            Ok(())
        })?;
        assert_eq!(stats.rows, 64);
        assert_eq!(stats.expanded_binary_bytes, expanded as u64);
        drop(prepared);
        Ok::<_, PhysicalError<Stop>>(())
    });
    result.unwrap();
    assert!(allocations.peak_requested_bytes >= expanded);
    assert!(
        allocations.peak_requested_bytes as u64 <= control.ledger.peak.load(Ordering::SeqCst),
        "{allocations:?}"
    );
    assert_eq!(allocations.live_requested_bytes, 0, "{allocations:?}");
    assert_eq!(
        allocations.unmatched_deallocation_bytes, 0,
        "{allocations:?}"
    );
    control.assert_drained();

    let mut control = Control::new();
    let limits = PhysicalLimits {
        max_expanded_binary_bytes: expanded - 1,
        ..PhysicalLimits::default()
    };
    let prepared = prepare(&bytes, limits, &mut control).unwrap();
    let mut visits = 0;
    let error = prepared
        .visit_batches(&[0], 64, &mut control, |_, _| {
            visits += 1;
            Ok(())
        })
        .unwrap_err();
    assert!(matches!(error, PhysicalError::Limit(_)), "{error:?}");
    assert_eq!(visits, 0, "over-budget expansion reached Arrow delivery");
    drop(prepared);
    control.assert_drained();
}

#[test]
fn widest_empty_dictionaries_keep_decoder_fixed_overhead_within_the_joint_permit() {
    use parquet::arrow::arrow_writer::ArrowWriterOptions;

    let fields = (0..512)
        .map(|index| Field::new(format!("c{index:03}"), DataType::Utf8, false))
        .collect::<Vec<_>>();
    let schema = Arc::new(Schema::new(fields));
    let columns = (0..512)
        .map(|_| Arc::new(StringArray::from(vec![""])) as arrow_array::ArrayRef)
        .collect::<Vec<_>>();
    let batch = RecordBatch::try_new(Arc::clone(&schema), columns).unwrap();
    let mut bytes = Vec::new();
    let properties = WriterProperties::builder()
        .set_compression(Compression::SNAPPY)
        .set_dictionary_enabled(true)
        .set_writer_version(WriterVersion::PARQUET_1_0)
        .set_statistics_enabled(EnabledStatistics::None)
        .build();
    // Hints are irrelevant to this physical route. Omitting the writer's large
    // optional hint keeps this stress case about fixed decoder overhead.
    let options = ArrowWriterOptions::new()
        .with_properties(properties)
        .with_skip_arrow_metadata(true);
    let mut writer = ArrowWriter::try_new_with_options(&mut bytes, schema, options).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    drop(batch);
    let selected = (0..512).collect::<Vec<_>>();
    let mut control = Control::new();
    let (result, allocations) = count_allocations(|| {
        let prepared = prepare(&bytes, PhysicalLimits::default(), &mut control)?;
        assert_eq!(prepared.schema().num_columns(), 512);
        let stats = prepared.visit_batches(&selected, 1, &mut control, |batch, _| {
            assert_eq!(batch.num_columns(), 512);
            for column in batch.columns() {
                let text = column.as_any().downcast_ref::<StringArray>().unwrap();
                assert!(!text.is_null(0));
                assert!(text.value(0).is_empty());
            }
            Ok(())
        })?;
        assert_eq!(stats.rows, 1);
        assert_eq!(stats.expanded_binary_bytes, 0);
        drop(prepared);
        Ok::<_, PhysicalError<Stop>>(())
    });
    result.unwrap();
    assert!(
        allocations.peak_requested_bytes as u64 <= control.ledger.peak.load(Ordering::SeqCst),
        "{allocations:?}"
    );
    assert_eq!(allocations.live_requested_bytes, 0, "{allocations:?}");
    assert_eq!(
        allocations.unmatched_deallocation_bytes, 0,
        "{allocations:?}"
    );
    control.assert_drained();
}

#[test]
fn a_visitor_can_refuse_a_semantic_reservation_through_its_current_control() {
    let bytes = flat_fixture(Compression::SNAPPY, true, WriterVersion::PARQUET_2_0);
    let mut control = Control::new();
    let prepared = prepare(&bytes, PhysicalLimits::default(), &mut control).unwrap();
    let metadata_only = control.ledger.live.load(Ordering::SeqCst);
    let mut visits = 0;
    let result = prepared.visit_batches(&[0, 1, 2], 1, &mut control, |_, current| {
        visits += 1;
        let live = current.ledger.live.load(Ordering::SeqCst);
        assert!(
            live > metadata_only,
            "scan and Arrow permits are still held"
        );
        current.limit = live;
        let _semantic_permit = current.reserve(1)?;
        panic!("a semantic allocation must not follow a refused reservation");
    });
    assert_eq!(result.unwrap_err().into_interrupted(), Some(Stop::Budget));
    assert_eq!(visits, 1);
    assert_eq!(control.ledger.live.load(Ordering::SeqCst), metadata_only);
    drop(prepared);
    control.assert_drained();
}

#[test]
fn gzip_opt_in_v1_v2_plain_and_dictionary_rows_match_independent_expected_values() {
    let codec = Compression::GZIP(Default::default());
    for dictionary in [false, true] {
        for version in [WriterVersion::PARQUET_1_0, WriterVersion::PARQUET_2_0] {
            let bytes = flat_fixture(codec, dictionary, version);
            let mut control = Control::new();
            let prepared = crate::physical::prepare_with_options(
                &bytes,
                PhysicalLimits::default(),
                crate::physical::PhysicalOptions::gzip_pages(),
                &mut control,
            )
            .unwrap();
            assert_eq!(prepared.schema().num_columns(), 3);
            let mut row_ordinal = 0;
            let stats = prepared
                .visit_batches(&[0, 1, 2], 2, &mut control, |batch, _| {
                    let ids = batch
                        .column(0)
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap();
                    let labels = batch
                        .column(1)
                        .as_any()
                        .downcast_ref::<StringArray>()
                        .unwrap();
                    let active = batch
                        .column(2)
                        .as_any()
                        .downcast_ref::<BooleanArray>()
                        .unwrap();
                    for row in 0..batch.num_rows() {
                        let expected_labels = [Some("alpha"), None, Some("βeta"), Some("gamma")];
                        assert_eq!(ids.value(row), row_ordinal as i64 + 1);
                        assert_eq!(
                            (!labels.is_null(row)).then(|| labels.value(row)),
                            expected_labels[row_ordinal]
                        );
                        assert_eq!(active.value(row), [true, false, true, true][row_ordinal]);
                        row_ordinal += 1;
                    }
                    Ok(())
                })
                .unwrap();
            assert_eq!(row_ordinal, 4);
            assert_eq!(stats.rows, 4);
            assert_eq!(stats.row_groups, 2);
            assert!(stats.pages > 0);
            assert!(
                stats.peak_working_bytes_upper_bound <= PhysicalLimits::default().max_working_bytes
            );
            drop(prepared);
            control.assert_drained();
        }
    }
}

#[path = "physical/hudi_v6_acceptance_tests.rs"]
mod hudi_v6;
