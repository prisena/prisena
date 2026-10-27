//! Range tests use immutable fixture segments created before helper execution.
//! A hole in the sparse fixture has no allocation and is never delivered. The
//! source is a trusted in-memory callback proof, with no FD/native authority.
use super::*;
use crate::physical::reader::{arrow_batch_handoffs, arrow_handoffs};
use crate::physical::{OwnedPhysicalBatch, prepare_owned};
use arrow_array::Int64Array;
use parquet::basic::{Compression, Encoding};
use parquet::data_type::Int64Type;
use parquet::file::metadata::{
    FileMetaData, ParquetMetaData, ParquetMetaDataWriter, RowGroupMetaData,
};
use parquet::file::properties::{EnabledStatistics, WriterProperties, WriterVersion};
use parquet::file::writer::{SerializedFileWriter, TrackedWrite};
use parquet::schema::parser::parse_message_type;
use parquet::schema::types::SchemaDescriptor;
use polars_parquet_format::thrift::protocol::TCompactOutputProtocol;
use polars_parquet_format::{
    DataPageHeader, DictionaryPageHeader, Encoding as WireEncoding, PageHeader, PageType,
};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
struct Ledger {
    held: u64,
    peak: u64,
    checkpoints: usize,
    reservations: usize,
    cancel_at: Option<usize>,
    limit: Option<u64>,
    fail_next_reservation: bool,
    last_reservation: u64,
}
#[derive(Clone, Default)]
struct Control(Arc<Mutex<Ledger>>);
struct Permit {
    ledger: Arc<Mutex<Ledger>>,
    bytes: u64,
}
impl Drop for Permit {
    fn drop(&mut self) {
        let mut ledger = self.ledger.lock().unwrap();
        assert!(ledger.held >= self.bytes);
        ledger.held -= self.bytes;
    }
}
impl PhysicalControl for Control {
    type Error = &'static str;
    type Permit = Permit;
    fn checkpoint(&mut self) -> std::result::Result<(), Self::Error> {
        let mut ledger = self.0.lock().unwrap();
        let ordinal = ledger.checkpoints;
        ledger.checkpoints += 1;
        if ledger.cancel_at == Some(ordinal) {
            return Err("original range checkpoint");
        }
        Ok(())
    }
    fn reserve(&mut self, bytes: u64) -> std::result::Result<Self::Permit, Self::Error> {
        let mut ledger = self.0.lock().unwrap();
        ledger.reservations += 1;
        if std::mem::take(&mut ledger.fail_next_reservation) {
            return Err("original range reservation");
        }
        let next = ledger.held.checked_add(bytes).ok_or("range shared limit")?;
        if ledger.limit.is_some_and(|limit| next > limit) {
            return Err("range shared limit");
        }
        ledger.last_reservation = bytes;
        ledger.held = next;
        ledger.peak = ledger.peak.max(next);
        Ok(Permit {
            ledger: Arc::clone(&self.0),
            bytes,
        })
    }
}
impl Control {
    fn held(&self) -> u64 {
        self.0.lock().unwrap().held
    }
    fn checks(&self) -> usize {
        self.0.lock().unwrap().checkpoints
    }
}
struct SourceOwner {
    _permit: Permit,
    dropped: Arc<AtomicBool>,
}
impl Drop for SourceOwner {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Release);
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Call {
    purpose: RangePurpose,
    start: u64,
    end: u64,
}
#[derive(Clone, Copy)]
enum Fault {
    None,
    Short(RangePurpose),
    Fail(RangePurpose),
}
#[derive(Clone)]
struct Source {
    segments: Arc<Vec<(u64, Arc<[u8]>)>>,
    length: u64,
    calls: Arc<Mutex<Vec<Call>>>,
    fault: Fault,
}
struct Delivered<P> {
    bytes: Vec<u8>,
    _permit: P,
}
impl<P> AsRef<[u8]> for Delivered<P> {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}
impl Source {
    fn whole(bytes: Arc<[u8]>) -> Self {
        let length = bytes.len() as u64;
        Self::segments(vec![(0, bytes)], length)
    }
    fn segments(segments: Vec<(u64, Arc<[u8]>)>, length: u64) -> Self {
        let calls = Arc::new(Mutex::new(Vec::with_capacity(1024)));
        // The trace belongs to the pre-existing test fixture, not helper work.
        drop(calls.lock().unwrap());
        Self {
            segments: Arc::new(segments),
            length,
            calls,
            fault: Fault::None,
        }
    }
    fn stored_bytes(&self) -> usize {
        self.segments.iter().map(|(_, bytes)| bytes.len()).sum()
    }
    fn trace(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
    fn column_calls(&self) -> usize {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|call| call.purpose == RangePurpose::ColumnChunk)
            .count()
    }
}
impl ExactRangeSource for Source {
    type Error = &'static str;
    fn length(&self) -> u64 {
        self.length
    }
    fn read_exact<C: PhysicalControl<Error = Self::Error>>(
        &self,
        purpose: RangePurpose,
        range: Range<u64>,
        scratch_bytes: u64,
        control: &mut C,
    ) -> std::result::Result<Bytes, Self::Error>
    where
        C::Permit: Send + 'static,
    {
        control.checkpoint()?;
        let length = usize::try_from(
            range
                .end
                .checked_sub(range.start)
                .ok_or("test source extent")?,
        )
        .map_err(|_| "test source extent")?;
        if range.end > self.length
            || length > 64 * 1024
            || scratch_bytes < length as u64 + 4096
            || size_of::<Delivered<C::Permit>>() > 4096
        {
            return Err("test source scratch or extent");
        }
        let input = self
            .segments
            .iter()
            .find_map(|(start, bytes)| {
                let relative = range.start.checked_sub(*start)?;
                let relative = usize::try_from(relative).ok()?;
                bytes.get(relative..relative.checked_add(length)?)
            })
            .ok_or("test source hole")?;
        let mut calls = self.calls.lock().unwrap();
        if calls.len() == calls.capacity() {
            return Err("test trace capacity");
        }
        calls.push(Call {
            purpose,
            start: range.start,
            end: range.end,
        });
        drop(calls);
        if matches!(self.fault, Fault::Fail(target) if target == purpose) {
            return Err("original range source failure");
        }
        // This is the SAME current ledger, reserved before the callback Vec and
        // Bytes owner allocation. All Bytes aliases retain this original pay.
        let permit = control.reserve(scratch_bytes)?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(length)
            .map_err(|_| "test callback allocation")?;
        bytes.extend_from_slice(input);
        if matches!(self.fault, Fault::Short(target) if target == purpose) {
            bytes.pop();
        }
        control.checkpoint()?;
        Ok(Bytes::from_owner(Delivered {
            bytes,
            _permit: permit,
        }))
    }
}

fn writer_fixture(
    groups: &[&[i64]],
    dictionary: bool,
    duplicate_ordinals: bool,
) -> (Arc<[u8]>, ParquetMetaData) {
    writer_fixture_columns(groups, dictionary, duplicate_ordinals, 1)
}
fn writer_fixture_columns(
    groups: &[&[i64]],
    dictionary: bool,
    duplicate_ordinals: bool,
    columns: usize,
) -> (Arc<[u8]>, ParquetMetaData) {
    writer_fixture_codec(
        groups,
        dictionary,
        duplicate_ordinals,
        columns,
        Compression::UNCOMPRESSED,
    )
}
fn writer_fixture_codec(
    groups: &[&[i64]],
    dictionary: bool,
    duplicate_ordinals: bool,
    columns: usize,
    codec: Compression,
) -> (Arc<[u8]>, ParquetMetaData) {
    let schema = if columns == 1 {
        "message fixture { REQUIRED INT64 value; }"
    } else {
        assert_eq!(columns, 2);
        "message fixture { REQUIRED INT64 value; REQUIRED INT64 sibling; }"
    };
    let schema = Arc::new(parse_message_type(schema).unwrap());
    let properties = Arc::new(
        WriterProperties::builder()
            .set_writer_version(WriterVersion::PARQUET_1_0)
            .set_compression(codec)
            .set_dictionary_enabled(dictionary)
            .set_statistics_enabled(EnabledStatistics::None)
            .set_data_page_size_limit(1024 * 1024)
            .set_write_batch_size(16_384)
            .build(),
    );
    let mut bytes = Vec::new();
    let mut writer = SerializedFileWriter::new(&mut bytes, schema, properties).unwrap();
    for values in groups {
        let mut group = writer.next_row_group().unwrap();
        for _ in 0..columns {
            let mut column = group.next_column().unwrap().unwrap();
            column
                .typed::<Int64Type>()
                .write_batch(values, None, None)
                .unwrap();
            column.close().unwrap();
        }
        group.close().unwrap();
    }
    let original = writer.close().unwrap();
    if !duplicate_ordinals {
        return (bytes.into(), original);
    }
    let groups = original
        .row_groups()
        .iter()
        .cloned()
        .map(|group| group.into_builder().set_ordinal(7).build().unwrap())
        .collect();
    let metadata = ParquetMetaData::new(original.file_metadata().clone(), groups);
    let start = footer_start(&bytes);
    let mut rewritten = Vec::new();
    let mut tracked = TrackedWrite::new(&mut rewritten);
    tracked.write_all(&bytes[..start]).unwrap();
    ParquetMetaDataWriter::new_with_tracked(tracked, &metadata)
        .finish()
        .unwrap();
    (rewritten.into(), metadata)
}
fn footer_start(bytes: &[u8]) -> usize {
    let tail = bytes.len() - 8;
    let length = u32::from_le_bytes(bytes[tail..tail + 4].try_into().unwrap()) as usize;
    tail - length
}
fn initial_io(bytes: &[u8]) -> u64 {
    (12 + bytes.len() - 8 - footer_start(bytes)) as u64
}
fn chunk_bytes(metadata: &ParquetMetaData) -> u64 {
    metadata
        .row_groups()
        .iter()
        .flat_map(|group| group.columns())
        .map(|column| column.compressed_size() as u64)
        .sum()
}
fn values(batch: &RecordBatch) -> Vec<i64> {
    batch
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap()
        .values()
        .to_vec()
}
fn prepared(
    source: Source,
    limits: RangeLimits,
    control: &mut Control,
) -> (
    RangePreparedParquet<Source, Permit, SourceOwner>,
    Arc<AtomicBool>,
) {
    let dropped = Arc::new(AtomicBool::new(false));
    let owner = SourceOwner {
        _permit: control.reserve(source.stored_bytes() as u64).unwrap(),
        dropped: Arc::clone(&dropped),
    };
    let prepared = prepare_ranges(source, owner, limits, control).unwrap();
    (prepared, dropped)
}
fn encode_page(header: &PageHeader, body: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    header
        .write_to_out_protocol(&mut TCompactOutputProtocol::new(&mut bytes))
        .unwrap();
    bytes.extend_from_slice(body);
    bytes
}
fn crc_dictionary_fixture() -> (Arc<[u8]>, ParquetMetaData) {
    // Independently known valid dictionary/RLE payloads; no untrusted bytes
    // reach a reference reader/materializer in this fixture construction.
    let schema = Arc::new(SchemaDescriptor::new(Arc::new(
        parse_message_type("message fixture { REQUIRED INT64 value; }").unwrap(),
    )));
    let body = 7i64.to_le_bytes();
    let dictionary = PageHeader::new(
        PageType::DICTIONARY_PAGE,
        8,
        8,
        Some(crc32fast::hash(&body) as i32),
        None,
        None,
        DictionaryPageHeader::new(1, WireEncoding::PLAIN, false),
        None,
    );
    let dictionary = encode_page(&dictionary, &body);
    let indices = [0, 6]; // zero-width dictionary ID, RLE count three.
    let data = PageHeader::new(
        PageType::DATA_PAGE,
        2,
        2,
        Some(crc32fast::hash(&indices) as i32),
        DataPageHeader::new(
            3,
            WireEncoding::RLE_DICTIONARY,
            WireEncoding::RLE,
            WireEncoding::BIT_PACKED,
            None,
        ),
        None,
        None,
        None,
    );
    let data = encode_page(&data, &indices);
    let total = dictionary.len() + data.len();
    let column = ColumnChunkMetaData::builder(schema.column(0))
        .set_encodings(vec![
            Encoding::PLAIN,
            Encoding::RLE_DICTIONARY,
            Encoding::RLE,
        ])
        .set_num_values(3)
        .set_compression(Compression::UNCOMPRESSED)
        .set_data_page_offset((4 + dictionary.len()) as i64)
        .set_dictionary_page_offset(Some(4))
        .set_total_compressed_size(total as i64)
        .set_total_uncompressed_size(total as i64)
        .build()
        .unwrap();
    let group = RowGroupMetaData::builder(Arc::clone(&schema))
        .set_num_rows(3)
        .set_total_byte_size(total as i64)
        .set_column_metadata(vec![column])
        .build()
        .unwrap();
    let metadata = ParquetMetaData::new(
        FileMetaData::new(1, 3, None, None, schema, None),
        vec![group],
    );
    let mut bytes = b"PAR1".to_vec();
    bytes.extend(dictionary);
    bytes.extend(data);
    ParquetMetaDataWriter::new_with_tracked(TrackedWrite::new(&mut bytes), &metadata)
        .finish()
        .unwrap();
    (bytes.into(), metadata)
}
fn sparse_relocated(bytes: &[u8], metadata: &ParquetMetaData, delta: i64) -> Source {
    let groups = metadata
        .row_groups()
        .iter()
        .cloned()
        .map(|group| {
            let columns = group
                .columns()
                .iter()
                .cloned()
                .map(|column| {
                    let data = column.data_page_offset() + delta;
                    let dictionary = column.dictionary_page_offset().map(|offset| offset + delta);
                    column
                        .into_builder()
                        .set_data_page_offset(data)
                        .set_dictionary_page_offset(dictionary)
                        .build()
                        .unwrap()
                })
                .collect();
            let offset = group.file_offset().map(|offset| offset + delta);
            let mut builder = group.into_builder().set_column_metadata(columns);
            if let Some(offset) = offset {
                builder = builder.set_file_offset(offset);
            }
            builder.build().unwrap()
        })
        .collect();
    let metadata = ParquetMetaData::new(metadata.file_metadata().clone(), groups);
    let mut footer_tail = Vec::new();
    ParquetMetaDataWriter::new(&mut footer_tail, &metadata)
        .finish()
        .unwrap();
    let start = footer_start(bytes);
    let relocated_footer = start as u64 + delta as u64;
    let length = relocated_footer + footer_tail.len() as u64;
    Source::segments(
        vec![
            (0, Arc::from(b"PAR1".as_slice())),
            (4 + delta as u64, Arc::from(&bytes[4..start])),
            (relocated_footer, footer_tail.into()),
        ],
        length,
    )
}

#[test]
fn range_rows_global_positions_and_explicit_alias_lease_match_the_owned_route() {
    let (bytes, metadata) = writer_fixture(&[&[10, 11], &[20, 21, 22]], false, true);
    let source = Source::whole(Arc::clone(&bytes));
    let mut control = Control::default();
    let (range, dropped) = prepared(source.clone(), RangeLimits::bounded_columns(), &mut control);
    assert_eq!(range.io_stats().returned_bytes, initial_io(&bytes));
    let mut cursor = range.reader(&[0], 1, control.clone()).unwrap();
    let first = cursor.next().unwrap().unwrap();
    let (first, first_row, lease) = first.into_parts();
    let alias = Arc::clone(first.column(0));
    assert_eq!(first_row, 0);
    let mut actual = values(&first);
    drop(first);
    let mut positions = vec![first_row];
    for batch in cursor.by_ref() {
        let batch = batch.unwrap();
        positions.push(batch.first_physical_row());
        actual.extend(values(batch.batch()));
    }
    assert!(cursor.is_complete());
    let stats = cursor.stats();
    assert_eq!(positions, [0, 1, 2, 3, 4]);
    assert_eq!(actual, [10, 11, 20, 21, 22]);
    assert_eq!(
        range.io_stats().requested_bytes,
        initial_io(&bytes) + chunk_bytes(&metadata)
    );
    assert_eq!(
        range.io_stats().returned_bytes,
        range.io_stats().requested_bytes
    );
    assert_eq!(range.io_stats().requests, source.trace().len());
    drop(cursor);
    drop(range);
    assert!(!dropped.load(Ordering::Acquire));
    assert_eq!(
        alias
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .values(),
        &[10]
    );
    drop(alias);
    assert!(
        control.held() > 0,
        "the explicit lease continues to retain the original pay"
    );
    drop(lease);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(control.held(), 0);

    let mut owned_control = Control::default();
    let owned = prepare_owned(bytes, (), PhysicalLimits::default(), &mut owned_control).unwrap();
    let mut owned_cursor = owned.reader(&[0], 1, owned_control.clone()).unwrap();
    let owned_values: Vec<_> = owned_cursor
        .by_ref()
        .flat_map(|batch| values(batch.unwrap().batch()))
        .collect();
    assert_eq!(owned_values, actual);
    let old = owned_cursor.stats();
    assert_eq!(
        (
            stats.rows,
            stats.batches,
            stats.row_groups,
            stats.column_chunks,
            stats.pages,
            stats.physical_values,
            stats.decoded_bytes,
            stats.dictionary_bytes,
            stats.expanded_binary_bytes,
            stats.work_steps
        ),
        (
            old.rows,
            old.batches,
            old.row_groups,
            old.column_chunks,
            old.pages,
            old.physical_values,
            old.decoded_bytes,
            old.dictionary_bytes,
            old.expanded_binary_bytes,
            old.work_steps
        )
    );
    drop(owned_cursor);
    drop(owned);
    assert_eq!(owned_control.held(), 0);
}

#[test]
fn sparse_dictionary_crc_ranges_keep_real_u64_offsets_without_padding_or_rewriting_pages() {
    let (bytes, metadata) = crc_dictionary_fixture();
    let source = sparse_relocated(&bytes, &metadata, 1i64 << 34);
    assert!(source.length() > u32::MAX as u64);
    assert!(source.stored_bytes() < 4096, "the hole has no allocation");
    let limits = RangeLimits {
        max_request_bytes: 3,
        max_callback_scratch_bytes: 4099,
        ..RangeLimits::bounded_columns()
    };
    let mut control = Control::default();
    let (range, _) = prepared(source.clone(), limits, &mut control);
    let mut reader = range.reader(&[0], 2, control.clone()).unwrap();
    let mut output = Vec::new();
    for batch in reader.by_ref() {
        output.extend(values(batch.unwrap().batch()));
    }
    assert_eq!(output, [7, 7, 7]);
    assert!(reader.is_complete());
    assert!(source.trace().iter().all(|call| call.end - call.start <= 3));
    assert!(
        source
            .trace()
            .iter()
            .filter(|call| call.purpose == RangePurpose::ColumnChunk)
            .all(|call| call.start > u32::MAX as u64)
    );
    assert_eq!(
        range.io_stats().requested_bytes,
        range.io_stats().returned_bytes
    );
    assert!(range.io_stats().column_chunk_requests > 10);
    drop(reader);
    drop(range);
    assert_eq!(control.held(), 0);
}

#[test]
fn complete_chunks_use_at_most_64_kib_callback_requests_with_exact_delivery_counts() {
    let input = (0..16_384).collect::<Vec<i64>>();
    let (bytes, metadata) = writer_fixture(&[&input], false, false);
    assert!(chunk_bytes(&metadata) > 64 * 1024);
    let source = Source::whole(Arc::clone(&bytes));
    let mut control = Control::default();
    let (range, _) = prepared(source.clone(), RangeLimits::bounded_columns(), &mut control);
    let mut reader = range.reader(&[0], 256, control.clone()).unwrap();
    let mut rows = 0;
    for batch in reader.by_ref() {
        rows += batch.unwrap().batch().num_rows();
    }
    assert_eq!(rows, input.len());
    assert!(reader.is_complete());
    let trace = source.trace();
    let columns: Vec<_> = trace
        .iter()
        .filter(|call| call.purpose == RangePurpose::ColumnChunk)
        .collect();
    assert!(columns.len() >= 3);
    assert!(trace.iter().all(|call| call.end - call.start <= 64 * 1024));
    assert!(columns.windows(2).all(|pair| pair[0].end == pair[1].start));
    assert_eq!(
        columns
            .iter()
            .map(|call| call.end - call.start)
            .sum::<u64>(),
        chunk_bytes(&metadata)
    );
    assert_eq!(
        reader.io_stats().returned_bytes,
        initial_io(&bytes) + chunk_bytes(&metadata)
    );
    drop(reader);
    drop(range);
    assert_eq!(control.held(), 0);
}

#[test]
fn cloned_preparations_share_one_cumulative_io_cap_and_readers_have_fresh_decode_state() {
    let (bytes, metadata) = writer_fixture(&[&[5, 6], &[7]], false, false);
    let source = Source::whole(Arc::clone(&bytes));
    let maximum = initial_io(&bytes) + chunk_bytes(&metadata);
    let limits = RangeLimits {
        max_requested_bytes: maximum,
        ..RangeLimits::bounded_columns()
    };
    let mut control = Control::default();
    let (range, _) = prepared(source.clone(), limits, &mut control);
    let clone = range.clone();
    let mut first = range.reader(&[0], 1, control.clone()).unwrap();
    let mut output = Vec::new();
    for batch in first.by_ref() {
        output.extend(values(batch.unwrap().batch()));
    }
    assert_eq!(output, [5, 6, 7]);
    assert!(first.is_complete());
    assert_eq!(clone.io_stats().requested_bytes, maximum);
    let calls = source.trace().len();
    let mut second = clone.reader(&[0], 1, control.clone()).unwrap();
    assert!(matches!(
        second.next(),
        Some(Err(PhysicalError::Limit("range requested bytes")))
    ));
    assert!(!second.is_complete());
    assert!(second.next().is_none());
    assert_eq!(
        source.trace().len(),
        calls,
        "clone cannot mint a new IO budget"
    );
    assert_eq!(range.io_stats(), clone.io_stats());
    drop(first);
    drop(second);
    drop(clone);
    drop(range);
    assert_eq!(control.held(), 0);

    let source = Source::whole(bytes);
    let (range, _) = prepared(source, RangeLimits::bounded_columns(), &mut control);
    let mut first = range.reader(&[0], 2, control.clone()).unwrap();
    let mut second = range.reader(&[0], 1, control.clone()).unwrap();
    assert_eq!(values(first.next().unwrap().unwrap().batch()), [5, 6]);
    assert_eq!(values(second.next().unwrap().unwrap().batch()), [5]);
    assert_eq!(values(second.next().unwrap().unwrap().batch()), [6]);
    assert_eq!(first.next().unwrap().unwrap().first_physical_row(), 2);
    drop(first);
    drop(second);
    drop(range);
    assert_eq!(control.held(), 0);
}

#[test]
fn source_limits_refuse_before_the_corresponding_source_handoff() {
    let (bytes, metadata) = writer_fixture(&[&[1, 2]], false, false);
    for limits in [
        RangeLimits {
            max_file_extent: bytes.len() as u64 - 1,
            ..RangeLimits::bounded_columns()
        },
        RangeLimits {
            max_request_bytes: 0,
            ..RangeLimits::bounded_columns()
        },
        RangeLimits {
            max_requests: 0,
            ..RangeLimits::bounded_columns()
        },
        RangeLimits {
            max_requested_bytes: 3,
            ..RangeLimits::bounded_columns()
        },
        RangeLimits {
            max_callback_scratch_bytes: 4099,
            ..RangeLimits::bounded_columns()
        },
    ] {
        let source = Source::whole(Arc::clone(&bytes));
        let mut control = Control::default();
        assert!(prepare_ranges(source.clone(), (), limits, &mut control).is_err());
        assert!(source.trace().is_empty());
        assert_eq!(control.held(), 0);
    }
    let exact = chunk_bytes(&metadata) as usize;
    for (maximum, success) in [(exact, true), (exact - 1, false)] {
        let source = Source::whole(Arc::clone(&bytes));
        let mut control = Control::default();
        let (range, _) = prepared(
            source.clone(),
            RangeLimits {
                max_column_bytes: maximum,
                ..RangeLimits::bounded_columns()
            },
            &mut control,
        );
        let mut reader = range.reader(&[0], 2, control.clone()).unwrap();
        let result = reader.next().unwrap();
        assert_eq!(result.is_ok(), success);
        if !success {
            assert_eq!(source.column_calls(), 0);
        }
        drop(result);
        drop(reader);
        drop(range);
        assert_eq!(control.held(), 0);
    }
}

#[test]
fn exact_request_count_boundary_and_framing_failures_preserve_original_causes() {
    let (bytes, _) = writer_fixture(&[&[1, 2]], false, false);
    for (maximum, success) in [(4, true), (3, false)] {
        let source = Source::whole(Arc::clone(&bytes));
        let mut control = Control::default();
        let (range, _) = prepared(
            source.clone(),
            RangeLimits {
                max_file_extent: bytes.len() as u64,
                max_requests: maximum,
                ..RangeLimits::bounded_columns()
            },
            &mut control,
        );
        assert_eq!(range.io_stats().requests, 3);
        let mut reader = range.reader(&[0], 2, control.clone()).unwrap();
        let first = reader.next().unwrap();
        assert_eq!(first.is_ok(), success);
        if !success {
            assert_eq!(first.err().unwrap(), PhysicalError::Limit("range requests"));
            assert_eq!(source.column_calls(), 0);
        } else {
            drop(first);
        }
        drop(reader);
        drop(range);
        assert_eq!(control.held(), 0);
    }
    for fault in [
        Fault::Short(RangePurpose::FramingAndFooter),
        Fault::Fail(RangePurpose::FramingAndFooter),
    ] {
        let mut source = Source::whole(Arc::clone(&bytes));
        source.fault = fault;
        let mut control = Control::default();
        let before = arrow_handoffs();
        let error = prepare_ranges(
            source.clone(),
            (),
            RangeLimits::bounded_columns(),
            &mut control,
        )
        .err()
        .unwrap();
        match fault {
            Fault::Short(_) => assert_eq!(error, PhysicalError::Invalid("range response length")),
            Fault::Fail(_) => assert_eq!(
                error.into_interrupted(),
                Some("original range source failure")
            ),
            Fault::None => unreachable!(),
        }
        assert_eq!(source.trace().len(), 1);
        assert_eq!(source.column_calls(), 0);
        assert_eq!(arrow_handoffs(), before);
        assert_eq!(control.held(), 0);
    }
}

#[test]
fn each_range_profile_ceiling_can_only_be_narrowed() {
    let (bytes, _) = writer_fixture(&[&[1]], false, false);
    let base = RangeLimits::bounded_columns();
    for widened in [
        RangeLimits {
            max_file_extent: base.max_file_extent + 1,
            ..base
        },
        RangeLimits {
            max_request_bytes: base.max_request_bytes + 1,
            ..base
        },
        RangeLimits {
            max_column_bytes: base.max_column_bytes + 1,
            ..base
        },
        RangeLimits {
            max_callback_scratch_bytes: base.max_callback_scratch_bytes + 1,
            ..base
        },
        RangeLimits {
            max_requested_bytes: base.max_requested_bytes + 1,
            ..base
        },
        RangeLimits {
            max_requests: base.max_requests + 1,
            ..base
        },
    ] {
        let source = Source::whole(Arc::clone(&bytes));
        let mut control = Control::default();
        assert!(prepare_ranges(source.clone(), (), widened, &mut control).is_err());
        assert_eq!(control.checks(), 1);
        assert_eq!(control.held(), 0);
        assert!(source.trace().is_empty());
    }
}

#[test]
fn short_source_error_and_corrupt_crc_refuse_before_arrow_without_completed_eof() {
    let (bytes, metadata) = crc_dictionary_fixture();
    for fault in [
        Fault::Short(RangePurpose::ColumnChunk),
        Fault::Fail(RangePurpose::ColumnChunk),
    ] {
        let mut source = Source::whole(Arc::clone(&bytes));
        source.fault = fault;
        let mut control = Control::default();
        let (range, _) = prepared(source.clone(), RangeLimits::bounded_columns(), &mut control);
        let before = arrow_handoffs();
        let mut reader = range.reader(&[0], 1, control.clone()).unwrap();
        let failure = reader.next().unwrap().err().unwrap();
        match fault {
            Fault::Short(_) => assert_eq!(failure, PhysicalError::Invalid("range response length")),
            Fault::Fail(_) => assert_eq!(
                failure.into_interrupted(),
                Some("original range source failure")
            ),
            Fault::None => unreachable!(),
        }
        assert_eq!(arrow_handoffs(), before);
        assert!(!reader.is_complete());
        assert!(reader.next().is_none());
        let stats = range.io_stats();
        assert!(stats.requested_bytes > stats.returned_bytes);
        drop(reader);
        drop(range);
        assert_eq!(control.held(), 0);
    }
    let mut corrupt = bytes.to_vec();
    let end = metadata.row_groups()[0].columns()[0].data_page_offset() as usize
        + metadata.row_groups()[0].columns()[0].compressed_size() as usize;
    // Corrupt the final actual stored byte, before the footer, retaining CRC.
    let at = end.min(footer_start(&bytes)) - 1;
    corrupt[at] ^= 1;
    let mut control = Control::default();
    let (range, _) = prepared(
        Source::whole(corrupt.into()),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let before = arrow_handoffs();
    let mut reader = range.reader(&[0], 1, control.clone()).unwrap();
    assert!(matches!(
        reader.next(),
        Some(Err(PhysicalError::Invalid("page-crc")))
    ));
    assert_eq!(arrow_handoffs(), before);
    assert!(!reader.is_complete());
    drop(reader);
    drop(range);
    assert_eq!(control.held(), 0);
}

#[test]
fn exact_callback_bytes_aliases_keep_one_original_reservation() {
    let source = Source::whole(Arc::from(b"PAR1".as_slice()));
    let mut control = Control::default();
    let bytes = source
        .read_exact(RangePurpose::FramingAndFooter, 0..4, 4100, &mut control)
        .unwrap();
    assert_eq!(control.held(), 4100);
    let alias = bytes.clone();
    let second = alias.slice(1..3);
    assert_eq!(control.held(), 4100);
    drop(bytes);
    drop(alias);
    assert_eq!(control.held(), 4100);
    assert_eq!(second.as_ref(), b"AR");
    drop(second);
    assert_eq!(control.held(), 0);
}

#[test]
fn cancellation_at_every_observed_range_checkpoint_keeps_the_original_cause_and_drains() {
    let (bytes, _) = writer_fixture(&[&[1, 2], &[3]], true, false);
    let source = Source::whole(Arc::clone(&bytes));
    let mut complete = Control::default();
    let (range, _) = prepared(source, RangeLimits::bounded_columns(), &mut complete);
    let mut reader = range.reader(&[0], 1, complete.clone()).unwrap();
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
            Ok(range) => match range.reader(&[0], 1, control.clone()) {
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
fn current_control_refusal_precedes_callback_buffer_and_arrow_retention_allocations() {
    let (bytes, _) = writer_fixture(&[&[1, 2]], false, false);
    let source = Source::whole(Arc::clone(&bytes));
    let mut control = Control::default();
    control.0.lock().unwrap().limit = Some(0);
    let result = prepare_ranges(
        source.clone(),
        (),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    assert_eq!(
        result.err().unwrap().into_interrupted(),
        Some("range shared limit")
    );
    assert!(source.trace().is_empty());
    assert_eq!(control.held(), 0);
    control.0.lock().unwrap().limit = None;
    let (range, _) = prepared(source, RangeLimits::bounded_columns(), &mut control);
    let mut reader = range.reader(&[0], 1, control.clone()).unwrap();
    let first = reader.next().unwrap().unwrap();
    let before = arrow_batch_handoffs();
    control.0.lock().unwrap().fail_next_reservation = true;
    assert!(matches!(
        reader.next(),
        Some(Err(PhysicalError::Interrupted(
            "original range reservation"
        )))
    ));
    assert_eq!(arrow_batch_handoffs(), before);
    assert!(!reader.is_complete());
    drop(reader);
    drop(range);
    assert!(control.held() > 0);
    drop(first);
    assert_eq!(control.held(), 0);
}

#[test]
fn empty_range_file_finishes_without_arrow_and_empty_projection_never_synthesizes_rows() {
    let (bytes, _) = writer_fixture(&[], false, false);
    let mut control = Control::default();
    let source = Source::whole(bytes);
    let (range, _) = prepared(source.clone(), RangeLimits::bounded_columns(), &mut control);
    let before = arrow_handoffs();
    assert!(matches!(
        range.reader(&[], 1, control.clone()),
        Err(PhysicalError::Unsupported("owned-empty-projection"))
    ));
    let mut reader = range.reader(&[0], 1, control.clone()).unwrap();
    assert!(reader.next().is_none());
    assert!(reader.is_complete());
    assert_eq!(
        (
            reader.stats().rows,
            reader.stats().batches,
            source.column_calls()
        ),
        (0, 0, 0)
    );
    assert_eq!(arrow_handoffs(), before);
    drop(reader);
    drop(range);
    assert_eq!(control.held(), 0);
}

#[test]
fn range_profile_keeps_the_existing_footer_row_ceiling_before_column_delivery() {
    let input = (0..16_385).collect::<Vec<i64>>();
    let (bytes, _) = writer_fixture(&[&input], false, false);
    let source = Source::whole(bytes);
    let mut control = Control::default();
    let before = arrow_handoffs();
    assert!(
        prepare_ranges(
            source.clone(),
            (),
            RangeLimits::bounded_columns(),
            &mut control
        )
        .is_err()
    );
    assert_eq!(source.column_calls(), 0);
    assert_eq!(arrow_handoffs(), before);
    assert_eq!(control.held(), 0);
}

#[test]
fn allocator_peak_covers_raw_callback_metadata_pages_and_retained_cross_group_outputs() {
    let (bytes, _) = writer_fixture_columns(&[&[10, 11], &[20, 21]], true, false, 2);
    let source = Source::whole(bytes);
    let outside_source = source.clone();
    let mut control = Control::default();
    assert_eq!(control.held(), 0);
    let ledger_limit =
        PhysicalLimits::default().max_working_bytes + source.stored_bytes() as u64 + 4096;
    control.0.lock().unwrap().limit = Some(ledger_limit);
    let dropped = Arc::new(AtomicBool::new(false));
    let outside_drop_flag = Arc::clone(&dropped);
    // Source/trace backing is pre-existing and remains alive after the epoch.
    // Its original covering reservation is retained by the prepared source.
    let source_permit = control.reserve(source.stored_bytes() as u64).unwrap();
    let ((), allocations) = crate::adversarial::count_allocations(|| {
        let source_owner = SourceOwner {
            _permit: source_permit,
            dropped,
        };
        let range = prepare_ranges(
            source,
            source_owner,
            RangeLimits::bounded_columns(),
            &mut control,
        )
        .unwrap();
        let mut reader = range.reader(&[0, 1], 1, control.clone()).unwrap();
        let caller_bytes =
            (4 * size_of::<RangePhysicalBatch<Source, Permit, Permit, SourceOwner>>()) as u64;
        let caller = control.reserve(caller_bytes).unwrap();
        let mut held = Vec::new();
        held.try_reserve_exact(4).unwrap();
        assert_eq!(held.capacity(), 4);
        for batch in reader.by_ref() {
            held.push(batch.unwrap());
        }
        assert!(reader.is_complete());
        assert!(
            reader.stats().peak_working_bytes_upper_bound
                <= PhysicalLimits::default().max_working_bytes
        );
        drop(reader);
        drop(range);
        assert!(!outside_drop_flag.load(Ordering::Acquire));
        drop(held);
        drop(caller);
        assert!(outside_drop_flag.load(Ordering::Acquire));
        assert_eq!(control.held(), 0);
    });
    let peak = control.0.lock().unwrap().peak;
    assert!(peak <= ledger_limit);
    assert!(allocations.calls > 0);
    assert!(
        allocations.peak_requested_bytes as u64 <= peak,
        "allocator {allocations:?}; paid peak {peak}"
    );
    assert_eq!(allocations.live_requested_bytes, 0, "{allocations:?}");
    assert_eq!(
        allocations.unmatched_deallocation_bytes, 0,
        "{allocations:?}"
    );
    assert!(!outside_source.trace().is_empty());
    assert_eq!(control.held(), 0);
}

#[test]
fn range_owned_types_are_send_when_current_owners_are_send_sync() {
    fn send<T: Send>() {}
    send::<RangeBatches<Source, Control, Permit, SourceOwner>>();
    send::<RangePhysicalBatch<Source, Permit, Permit, SourceOwner>>();
    send::<OwnedPhysicalBatch<Permit, Permit, SourceOwner>>();
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn first_published_range_io_stats_has_no_lazy_native_allocation() {
    let (bytes, _) = writer_fixture(&[&[1, 2]], false, false);
    let source = Source::whole(bytes);
    let mut control = Control::default();
    let (range, _) = prepared(source, RangeLimits::bounded_columns(), &mut control);
    // Caller controls/source traces were already locked by preparation. This
    // narrow epoch covers only the first lock of the newly published meter.
    let (stats, allocations) = crate::adversarial::count_allocations(|| range.io_stats());
    assert!(stats.requests >= 3);
    assert_eq!(allocations.calls, 0, "{allocations:?}");
    assert_eq!(allocations.requested_bytes, 0, "{allocations:?}");
    drop(range);
    assert_eq!(control.held(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn native_meter_initializer_requests_exactly_one_prepaid_64_byte_box() {
    let before = meter_initializations();
    let mut control = Control::default();
    let permit = control.reserve(64).unwrap();
    let (meter, allocations) = crate::adversarial::count_allocations(|| {
        initialize_meter::<&str>(Meter {
            limits: RangeLimits::bounded_columns(),
            stats: RangeIoStats::default(),
        })
        .unwrap()
    });
    assert_eq!(NATIVE_METER_MUTEX_BOX_BYTES, 64);
    assert_eq!(meter_initializations(), before + 1);
    assert_eq!(allocations.calls, 1, "{allocations:?}");
    assert_eq!(allocations.requested_bytes, 64, "{allocations:?}");
    assert_eq!(allocations.max_request, 64, "{allocations:?}");
    assert_eq!(allocations.live_requested_bytes, 64, "{allocations:?}");
    assert_eq!(control.held(), 64);
    let ((), again) = crate::adversarial::count_allocations(|| drop(meter.lock().unwrap()));
    assert_eq!(again.calls, 0, "{again:?}");
    drop(meter);
    assert_eq!(control.held(), 64, "covering grant outlives the native Box");
    drop(permit);
    assert_eq!(control.held(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
struct OwnerBoundControl {
    inner: Control,
    owner_bytes: u64,
    owner_limit: u64,
    owner_requests: usize,
}
#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
impl PhysicalControl for OwnerBoundControl {
    type Error = &'static str;
    type Permit = Permit;
    fn checkpoint(&mut self) -> std::result::Result<(), Self::Error> {
        self.inner.checkpoint()
    }
    fn reserve(&mut self, bytes: u64) -> std::result::Result<Self::Permit, Self::Error> {
        if bytes == self.owner_bytes {
            self.owner_requests += 1;
            if bytes > self.owner_limit {
                return Err("original native meter owner budget");
            }
        }
        self.inner.reserve(bytes)
    }
}
#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
fn expected_native_owner_bytes() -> u64 {
    cursor::arc_bytes::<PreparedOwner<RangeData<Source>, Permit, SourceOwner>, &str>().unwrap() + 64
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn exact_native_owner_budget_accepts_and_one_less_refuses_before_initializer() {
    let (bytes, _) = writer_fixture(&[&[1, 2]], false, false);
    let source = Source::whole(bytes);
    let mut control = Control::default();
    let expected = expected_native_owner_bytes();
    for admitted in [expected - 1, expected] {
        let dropped = Arc::new(AtomicBool::new(false));
        let owner = SourceOwner {
            _permit: control.reserve(source.stored_bytes() as u64).unwrap(),
            dropped: Arc::clone(&dropped),
        };
        let mut bounded = OwnerBoundControl {
            inner: control.clone(),
            owner_bytes: expected,
            owner_limit: admitted,
            owner_requests: 0,
        };
        let before = meter_initializations();
        let result = prepare_ranges(
            source.clone(),
            owner,
            RangeLimits::bounded_columns(),
            &mut bounded,
        );
        assert_eq!(
            bounded.owner_requests, 1,
            "one original complete owner reservation"
        );
        if admitted < expected {
            let failure = result
                .err()
                .expect("one less must refuse the owner reservation");
            assert_eq!(
                failure.into_interrupted(),
                Some("original native meter owner budget")
            );
            // This sentinel is the real allocator-verified initializer above,
            // not a stand-in for a resource/producer drain.
            assert_eq!(meter_initializations(), before);
        } else {
            let range = result.unwrap();
            assert_eq!(range.inner._owner_permit.bytes, expected);
            assert_eq!(meter_initializations(), before + 1);
            let (_, first_lock) = crate::adversarial::count_allocations(|| range.io_stats());
            assert_eq!(first_lock.calls, 0, "{first_lock:?}");
            drop(range);
        }
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(control.held(), 0);
    }
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn native_meter_original_owner_grant_outlives_producer_until_last_output_lease() {
    let (bytes, _) = writer_fixture(&[&[10, 11]], false, false);
    let mut control = Control::default();
    let (range, dropped) = prepared(
        Source::whole(bytes),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let expected = expected_native_owner_bytes();
    assert_eq!(range.inner._owner_permit.bytes, expected);
    let weak = Arc::downgrade(&range.inner);
    let mut reader = range.reader(&[0], 1, control.clone()).unwrap();
    let (batch, row, lease) = reader.next().unwrap().unwrap().into_parts();
    let alias = Arc::clone(batch.column(0));
    assert_eq!(row, 0);
    drop(batch);
    drop(reader); // Actual producer state and its working decoder are gone.
    drop(range);
    assert!(!dropped.load(Ordering::Acquire));
    {
        let owner = weak
            .upgrade()
            .expect("the output lease retains the original owner");
        assert_eq!(
            owner._owner_permit.bytes, expected,
            "includes the same native 64B term"
        );
        assert!(control.held() >= expected);
        let (_, after_producer) = crate::adversarial::count_allocations(|| owner.source.stats());
        assert_eq!(after_producer.calls, 0, "{after_producer:?}");
    }
    assert_eq!(
        alias
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .values(),
        &[10]
    );
    drop(alias);
    assert!(
        weak.upgrade().is_some(),
        "consumer still retains its explicit covering lease"
    );
    drop(lease);
    assert!(weak.upgrade().is_none());
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(
        control.held(),
        0,
        "last lease releases the complete original pay"
    );
}

#[derive(Default)]
struct CapturedFenceControl {
    checkpoints: usize,
    reservations: usize,
}
impl PhysicalControl for CapturedFenceControl {
    type Error = &'static str;
    type Permit = ();
    fn checkpoint(&mut self) -> std::result::Result<(), Self::Error> {
        self.checkpoints += 1;
        Ok(())
    }
    fn reserve(&mut self, _: u64) -> std::result::Result<(), Self::Error> {
        self.reservations += 1;
        Err("oversized captured member must not reserve")
    }
}

#[test]
fn captured_actual_eight_mib_boundary_reads_rows_and_one_larger_refuses_before_allocations() {
    let (tiny, _) = writer_fixture(&[&[1, 2]], false, false);
    let start = footer_start(&tiny);
    let limits = PhysicalLimits::default();
    assert_eq!(limits.max_file_bytes, 8 * 1024 * 1024);
    let padded = |length: usize| -> Arc<[u8]> {
        // This is a real captured-file gap before its footer. The genuine
        // column Pages and every declared absolute column offset stay put;
        // neither this test nor the range scanner rebases a compact buffer.
        let mut file = Vec::with_capacity(length);
        file.extend_from_slice(&tiny[..start]);
        file.resize(length - (tiny.len() - start), 0);
        file.extend_from_slice(&tiny[start..]);
        assert_eq!(file.len(), length);
        file.into()
    };
    // Both complete immutable sources exist before the refusal allocation epoch.
    let exact = padded(limits.max_file_bytes);
    let one_larger = padded(limits.max_file_bytes + 1);
    let mut control = Control::default();
    let borrowed = crate::physical::prepare(&exact, limits, &mut control).unwrap();
    let mut decoded = Vec::new();
    let stats = borrowed
        .visit_batches(&[0], 1, &mut control, |batch, _| {
            decoded.extend(values(batch));
            Ok(())
        })
        .unwrap();
    assert_eq!(decoded, [1, 2]);
    assert_eq!(stats.rows, 2);
    drop(borrowed);
    assert_eq!(control.held(), 0);
    let owned = prepare_owned(Arc::clone(&exact), (), limits, &mut control).unwrap();
    let mut reader = owned.reader(&[0], 1, control.clone()).unwrap();
    decoded.clear();
    for batch in reader.by_ref() {
        decoded.extend(values(batch.unwrap().batch()));
    }
    assert!(reader.is_complete());
    assert_eq!(decoded, [1, 2]);
    assert_eq!(reader.stats().rows, 2);
    drop(reader);
    drop(owned);
    assert_eq!(control.held(), 0);

    let before_arrow = arrow_handoffs();
    let before_batch = arrow_batch_handoffs();
    let mut fence = CapturedFenceControl::default();
    let ((borrowed, owned), allocations) = crate::adversarial::count_allocations(|| {
        (
            crate::physical::prepare(&one_larger, limits, &mut fence)
                .err()
                .unwrap(),
            prepare_owned(Arc::clone(&one_larger), (), limits, &mut fence)
                .err()
                .unwrap(),
        )
    });
    assert_eq!(borrowed, PhysicalError::Limit("captured member bytes"));
    assert_eq!(owned, PhysicalError::Limit("captured member bytes"));
    assert_eq!(fence.reservations, 0, "no metadata/Page/Arrow admission");
    assert!(
        fence.checkpoints > 0,
        "the current control is still checked"
    );
    assert_eq!(arrow_handoffs(), before_arrow);
    assert_eq!(arrow_batch_handoffs(), before_batch);
    assert_eq!(allocations.calls, 0, "{allocations:?}");
    assert_eq!(allocations.requested_bytes, 0, "{allocations:?}");
    assert_eq!(allocations.live_requested_bytes, 0, "{allocations:?}");
}

#[test]
fn range_gzip_requires_opt_in_and_keeps_exact_source_and_batch_contract() {
    let (bytes, _) = writer_fixture_codec(
        &[&[11, 22, 33]],
        false,
        false,
        1,
        Compression::GZIP(Default::default()),
    );
    let mut control = Control::default();
    let standard = prepare_ranges(
        Source::whole(bytes.clone()),
        (),
        RangeLimits::bounded_columns(),
        &mut control,
    )
    .unwrap();
    assert!(matches!(
        standard
            .reader(&[0], 2, control.clone())
            .unwrap()
            .next()
            .unwrap(),
        Err(PhysicalError::Unsupported("compression"))
    ));
    drop(standard);
    assert_eq!(control.held(), 0);
    let prepared = super::prepare_ranges_with_options(
        Source::whole(bytes),
        (),
        RangeLimits::bounded_columns(),
        super::super::PhysicalOptions::gzip_pages(),
        &mut control,
    )
    .unwrap();
    let mut cursor = prepared.reader(&[0], 2, control.clone()).unwrap();
    let mut actual = Vec::new();
    for batch in cursor.by_ref() {
        actual.extend(values(batch.unwrap().batch()));
    }
    assert!(cursor.is_complete());
    assert_eq!(actual, vec![11, 22, 33]);
    assert!(prepared.io_stats().column_chunk_requests > 0);
    drop(cursor);
    drop(prepared);
    assert_eq!(control.held(), 0);
}
#[path = "int8_tests.rs"]
mod int8;

#[path = "schema_only_tests.rs"]
mod schema_only_tests;

#[path = "owned_arrow_batch_tests.rs"]
mod owned_arrow_batch_tests;

#[path = "flat_owned_tests.rs"]
mod flat_owned;

#[test]
fn physical_allocation_ceiling_is_borrowed_footer_geometry_not_decoded_row_evidence() {
    for empty in [false, true] {
        let (bytes, _) = if empty {
            writer_fixture(&[], false, false)
        } else {
            writer_fixture(&[&[1, 2], &[3]], false, false)
        };
        let mut control = Control::default();
        let source = Source::whole(bytes);
        let (range, _) = prepared(source.clone(), RangeLimits::bounded_columns(), &mut control);
        let expected = if empty { 0 } else { 3 };
        assert_eq!(range.physical_row_allocation_bound(), Some(expected));
        assert_eq!(
            source.column_calls(),
            0,
            "the scalar borrow cannot decode data"
        );
        let mut reader = range.reader(&[0], 1, control.clone()).unwrap();
        if !empty {
            assert!(!reader.is_complete());
        }
        for batch in reader.by_ref() {
            drop(batch.unwrap());
        }
        assert!(reader.is_complete());
        assert_eq!(reader.stats().rows, usize::try_from(expected).unwrap());
        drop(reader);
        drop(range);
        assert_eq!(control.held(), 0);
    }
    let (bytes, _) = writer_fixture(&[&[1, 2], &[3]], false, true);
    let mut control = Control::default();
    let source = Source::whole(bytes);
    let (range, _) = prepared(source.clone(), RangeLimits::bounded_columns(), &mut control);
    assert_eq!(
        range.physical_row_allocation_bound(),
        None,
        "contradictory explicit ordinal refuses this allocation proof"
    );
    assert_eq!(source.column_calls(), 0);
    drop(range);
    assert_eq!(control.held(), 0);
}

#[path = "read_metadata_tests.rs"]
mod read_metadata_tests;

fn footer_evidence_fixture(groups: &[&[i64]]) -> (Arc<[u8]>, ParquetMetaData) {
    use parquet::data_type::{ByteArray, ByteArrayType};

    let schema = Arc::new(
        parse_message_type(
            "message physical_rows { REQUIRED INT64 physical_id = 41; \
             OPTIONAL BINARY region (STRING) = 42; }",
        )
        .unwrap(),
    );
    let properties = Arc::new(
        WriterProperties::builder()
            .set_created_by("footer-evidence-real-writer".to_owned())
            .set_writer_version(WriterVersion::PARQUET_1_0)
            .set_compression(Compression::UNCOMPRESSED)
            .set_dictionary_enabled(false)
            .set_statistics_enabled(EnabledStatistics::Chunk)
            .set_offset_index_disabled(true)
            .build(),
    );
    let mut bytes = Vec::new();
    let mut writer = SerializedFileWriter::new(&mut bytes, schema, properties).unwrap();
    for ids in groups {
        let mut group = writer.next_row_group().unwrap();
        let mut id = group.next_column().unwrap().unwrap();
        id.typed::<Int64Type>()
            .write_batch(ids, None, None)
            .unwrap();
        id.close().unwrap();
        let texts = vec![ByteArray::from("north"); ids.len()];
        let definitions = vec![1; ids.len()];
        let mut region = group.next_column().unwrap().unwrap();
        region
            .typed::<ByteArrayType>()
            .write_batch(&texts, Some(&definitions), None)
            .unwrap();
        region.close().unwrap();
        group.close().unwrap();
    }
    let metadata = writer.close().unwrap();
    (bytes.into(), metadata)
}

#[test]
fn footer_evidence_borrows_real_schema_and_groups_without_allocation_io_or_payment() {
    use crate::physical::FooterStatisticsCoverage;
    use parquet::basic::{CompressionCodec, ConvertedType, LogicalType, Repetition, Type};

    // Fixture creation and the existing checked construction are outside the
    // measurement epoch. No data reader, schema builder or writer is warmed
    // as part of a footer_evidence call.
    let (bytes, original) = footer_evidence_fixture(&[&[10, 20, 30], &[40, 50]]);
    assert_eq!(original.num_row_groups(), 2);
    assert!(original.row_group(0).column(0).statistics().is_some());
    assert!(original.row_group(1).column(1).statistics().is_some());
    let source = Source::whole(Arc::clone(&bytes));
    let mut control = Control::default();
    let (range, dropped) = prepared(source.clone(), RangeLimits::bounded_columns(), &mut control);
    // This is a private test observation of the actual prepared metadata, not
    // a new public raw-metadata or statistics accessor.
    assert!(
        range
            .inner
            .metadata
            .row_group(0)
            .column(0)
            .statistics()
            .is_none()
    );
    let before_io = range.io_stats();
    let before_calls = source.trace();
    let before = {
        let mut ledger = control.0.lock().unwrap();
        ledger.cancel_at = Some(ledger.checkpoints);
        ledger.fail_next_reservation = true;
        (
            ledger.held,
            ledger.peak,
            ledger.checkpoints,
            ledger.reservations,
        )
    };
    let ((footer, encoded_kinds), allocations) = crate::adversarial::count_allocations(|| {
        let footer = range.footer_evidence();
        let mut encoded_kinds = 0;
        for index in 0..footer.row_group_count() {
            let group = footer.row_group(index).unwrap();
            let expected = original.row_group(index);
            assert_eq!(group.declared_rows(), expected.num_rows());
            assert_eq!(
                group.declared_uncompressed_bytes(),
                expected.total_byte_size()
            );
            assert_eq!(
                group.sum_declared_compressed_bytes(),
                expected.compressed_size()
            );
            assert_eq!(group.ordinal(), expected.ordinal());
            assert_eq!(group.declared_file_offset(), expected.file_offset());
            assert_eq!(group.column_count(), 2);
            for column_index in 0..group.column_count() {
                let column = group.column(column_index).unwrap();
                let expected = expected.column(column_index);
                assert_eq!(column.path(), expected.column_path().parts());
                assert_eq!(column.physical_type(), expected.column_type());
                assert_eq!(column.codec(), CompressionCodec::UNCOMPRESSED);
                for encoding in column.encodings() {
                    assert!(expected.encodings_mask().is_set(encoding));
                    encoded_kinds += 1;
                }
                assert_eq!(column.declared_values(), expected.num_values());
                assert_eq!(
                    column.declared_compressed_bytes(),
                    expected.compressed_size()
                );
                assert_eq!(
                    column.declared_uncompressed_bytes(),
                    expected.uncompressed_size()
                );
                assert_eq!(
                    column.declared_data_page_offset(),
                    expected.data_page_offset()
                );
                assert_eq!(column.declared_dictionary_page_offset(), None);
                assert_eq!(column.declared_metadata_offset(), expected.file_offset());
                assert_eq!(
                    column.statistics_coverage(),
                    FooterStatisticsCoverage::NotCaptured
                );
                assert!(group.column(usize::MAX).is_none());
            }
        }
        let schema = footer.schema();
        assert_eq!(schema.name(), "physical_rows");
        assert_eq!(schema.physical_type(), None);
        assert_eq!(schema.repetition(), None);
        assert_eq!(schema.field_id(), None);
        assert_eq!(schema.child_count(), 2);
        let id = schema.child(0).unwrap();
        assert_eq!(id.name(), "physical_id");
        assert_eq!(id.physical_type(), Some(Type::INT64));
        assert_eq!(id.repetition(), Some(Repetition::REQUIRED));
        assert_eq!(id.field_id(), Some(41));
        assert_eq!(id.converted_type(), ConvertedType::NONE);
        assert_eq!(id.logical_type(), None);
        assert_eq!(id.child_count(), 0);
        assert!(id.child(0).is_none());
        let region = schema.child(1).unwrap();
        assert_eq!(region.name(), "region");
        assert_eq!(region.physical_type(), Some(Type::BYTE_ARRAY));
        assert_eq!(region.repetition(), Some(Repetition::OPTIONAL));
        assert_eq!(region.field_id(), Some(42));
        assert_eq!(region.converted_type(), ConvertedType::UTF8);
        assert_eq!(region.logical_type(), Some(&LogicalType::String));
        assert!(schema.child(2).is_none());
        assert!(schema.child(usize::MAX).is_none());
        assert!(footer.row_group(2).is_none());
        assert!(footer.row_group(usize::MAX).is_none());
        (footer, encoded_kinds)
    });
    assert!(encoded_kinds >= 4);
    assert_eq!(footer.version(), original.file_metadata().version());
    assert_eq!(footer.declared_rows(), 5);
    assert_eq!(footer.created_by(), Some("footer-evidence-real-writer"));
    assert_eq!(footer.source_length(), bytes.len() as u64);
    assert_eq!(
        footer.footer_body_range(),
        footer_start(&bytes) as u64..bytes.len() as u64 - 8
    );
    assert_eq!(
        footer.schema().child(1).unwrap().name().as_ptr(),
        range.schema().root_schema().get_fields()[1].name().as_ptr(),
        "name is borrowed from this original schema, not copied"
    );
    assert_eq!(allocations.calls, 0, "{allocations:?}");
    assert_eq!(allocations.requested_bytes, 0, "{allocations:?}");
    assert_eq!(allocations.live_requested_bytes, 0, "{allocations:?}");
    assert_eq!(
        allocations.unmatched_deallocation_bytes, 0,
        "{allocations:?}"
    );
    assert_eq!(range.io_stats(), before_io);
    assert_eq!(source.trace(), before_calls);
    assert_eq!(source.column_calls(), 0);
    {
        let ledger = control.0.lock().unwrap();
        assert_eq!(
            (
                ledger.held,
                ledger.peak,
                ledger.checkpoints,
                ledger.reservations
            ),
            before
        );
        assert!(
            ledger.fail_next_reservation,
            "no source/control reserve was attempted"
        );
    }
    assert!(!dropped.load(Ordering::Acquire));
    drop(range);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(control.held(), 0);
}

#[test]
fn footer_evidence_empty_file_preserves_schema_without_inventing_group_or_rows() {
    let (bytes, original) = footer_evidence_fixture(&[]);
    let source = Source::whole(Arc::clone(&bytes));
    let mut control = Control::default();
    let (range, dropped) = prepared(source.clone(), RangeLimits::bounded_columns(), &mut control);
    let (summary, allocations) = crate::adversarial::count_allocations(|| {
        let footer = range.footer_evidence();
        assert!(footer.row_group(0).is_none());
        assert!(footer.row_group(usize::MAX).is_none());
        let schema = footer.schema();
        assert_eq!(schema.child_count(), 2);
        assert_eq!(schema.child(0).unwrap().field_id(), Some(41));
        assert_eq!(schema.child(1).unwrap().field_id(), Some(42));
        (
            footer.declared_rows(),
            footer.row_group_count(),
            footer.footer_body_range(),
        )
    });
    assert_eq!(
        summary,
        (0, 0, footer_start(&bytes) as u64..bytes.len() as u64 - 8)
    );
    assert_eq!(original.file_metadata().num_rows(), 0);
    assert_eq!(allocations.calls, 0, "{allocations:?}");
    assert_eq!(source.column_calls(), 0);
    drop(range);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(control.held(), 0);
}

#[test]
fn footer_evidence_borrow_remains_under_the_original_last_prepared_owner() {
    let (bytes, _) = footer_evidence_fixture(&[&[7], &[8, 9]]);
    let mut control = Control::default();
    let (range, dropped) = prepared(
        Source::whole(bytes),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let held = control.held();
    assert!(held > 0);
    let last = range.clone();
    drop(range);
    assert_eq!(control.held(), held);
    assert!(!dropped.load(Ordering::Acquire));
    {
        // Copying the view copies a borrow, not an owner. Every nested string,
        // path and annotation here remains tied to this same last preparation.
        let footer = last.footer_evidence();
        let copy = footer;
        let group = copy.row_group(1).unwrap();
        let path = group.column(1).unwrap().path();
        let annotation = copy.schema().child(1).unwrap().logical_type().unwrap();
        assert_eq!(path[0], "region");
        assert_eq!(annotation, &parquet::basic::LogicalType::String);
        assert_eq!(group.declared_rows(), 2);
        assert_eq!(control.held(), held);
        assert!(!dropped.load(Ordering::Acquire));
    }
    drop(last);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(control.held(), 0);
}

#[test]
fn footer_evidence_indices_are_local_and_do_not_rebind_another_preparation() {
    let (first, _) = footer_evidence_fixture(&[&[1, 2, 3], &[4, 5]]);
    let (second, _) = footer_evidence_fixture(&[]);
    let mut first_control = Control::default();
    let mut second_control = Control::default();
    let (first, first_dropped) = prepared(
        Source::whole(first),
        RangeLimits::bounded_columns(),
        &mut first_control,
    );
    let (second, second_dropped) = prepared(
        Source::whole(second),
        RangeLimits::bounded_columns(),
        &mut second_control,
    );
    let first_view = first.footer_evidence();
    let second_view = second.footer_evidence();
    assert_eq!(first_view.declared_rows(), 5);
    assert_eq!(second_view.declared_rows(), 0);
    assert!(first_view.row_group(1).is_some());
    assert!(second_view.row_group(1).is_none());
    assert!(first_view.row_group(1).unwrap().column(2).is_none());
    assert_eq!(second_view.schema().child(0).unwrap().field_id(), Some(41));
    drop(first);
    assert!(first_dropped.load(Ordering::Acquire));
    assert_eq!(first_control.held(), 0);
    assert!(!second_dropped.load(Ordering::Acquire));
    drop(second);
    assert!(second_dropped.load(Ordering::Acquire));
    assert_eq!(second_control.held(), 0);
}

#[test]
fn explicit_gzip_options_survive_flat_owned_and_both_schema_range_loaders() {
    let (bytes, _) = writer_fixture_codec(
        &[&[11, 22, 33]],
        false,
        false,
        1,
        Compression::GZIP(Default::default()),
    );
    let mut control = Control::default();
    let standard = prepare_ranges(
        Source::whole(bytes.clone()),
        (),
        RangeLimits::bounded_columns(),
        &mut control,
    )
    .unwrap();
    assert!(matches!(
        standard
            .reader_flat_owned(&[0], 2, control.clone())
            .unwrap()
            .next()
            .unwrap(),
        Err(PhysicalError::Unsupported("compression"))
    ));
    drop(standard);
    assert_eq!(control.held(), 0);

    let source = Source::whole(bytes);
    let dropped = Arc::new(AtomicBool::new(false));
    let owner = SourceOwner {
        _permit: control.reserve(source.stored_bytes() as u64).unwrap(),
        dropped: Arc::clone(&dropped),
    };
    let prepared = super::prepare_ranges_with_options(
        source,
        owner,
        RangeLimits::bounded_columns(),
        super::super::PhysicalOptions::gzip_pages(),
        &mut control,
    )
    .unwrap();
    let mut flat = prepared
        .reader_flat_owned(&[0], 2, control.clone())
        .unwrap();
    let mut actual = Vec::new();
    for batch in flat.by_ref() {
        actual.extend(values(batch.unwrap().batch()));
    }
    assert!(flat.is_complete());
    assert_eq!(actual, vec![11, 22, 33]);
    drop(flat);

    let schema = prepared.schema_only(&mut control).unwrap();
    let mut reader = prepared
        .reader_with_schema(schema, &[0], 2, control.clone())
        .unwrap();
    actual.clear();
    for batch in reader.by_ref() {
        actual.extend(values(batch.unwrap().batch()));
    }
    assert!(reader.is_complete());
    assert_eq!(actual, vec![11, 22, 33]);
    drop(reader);

    let schema = prepared.schema_only_flat_owned(&mut control).unwrap();
    let mut reader = prepared
        .reader_with_schema_flat_owned(schema, &[0], 2, control.clone())
        .unwrap();
    actual.clear();
    for batch in reader.by_ref() {
        actual.extend(values(batch.unwrap().batch()));
    }
    assert!(reader.is_complete());
    assert_eq!(actual, vec![11, 22, 33]);
    assert!(!dropped.load(Ordering::Acquire));
    drop(prepared);
    assert!(!dropped.load(Ordering::Acquire));
    drop(reader);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(control.held(), 0);
}
