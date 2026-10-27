use super::*;
use crate::physical::reader::{arrow_batch_handoffs, arrow_handoffs};
use arrow_array::Int64Array;
use parquet::basic::Compression;
use parquet::data_type::Int64Type;
use parquet::file::metadata::{ParquetMetaData, ParquetMetaDataWriter};
use parquet::file::properties::{EnabledStatistics, WriterProperties, WriterVersion};
use parquet::file::writer::{SerializedFileWriter, TrackedWrite};
use parquet::schema::parser::parse_message_type;
use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
struct Ledger {
    held: u64,
    peak: u64,
    checkpoints: usize,
    cancel_at: Option<usize>,
    fail_next_reservation: bool,
}

#[derive(Clone, Default)]
struct Control(Arc<Mutex<Ledger>>);

struct Permit {
    ledger: Arc<Mutex<Ledger>>,
    bytes: u64,
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.ledger.lock().unwrap().held -= self.bytes;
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
            return Err("original source checkpoint");
        }
        Ok(())
    }
    fn reserve(&mut self, bytes: u64) -> std::result::Result<Permit, Self::Error> {
        let mut ledger = self.0.lock().unwrap();
        if std::mem::take(&mut ledger.fail_next_reservation) {
            return Err("original reservation stop");
        }
        ledger.held += bytes;
        ledger.peak = ledger.peak.max(ledger.held);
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

fn source(groups: &[&[i64]], duplicate_ordinals: bool) -> Arc<[u8]> {
    source_with_codec(groups, duplicate_ordinals, Compression::UNCOMPRESSED)
}
fn source_with_codec(groups: &[&[i64]], duplicate_ordinals: bool, codec: Compression) -> Arc<[u8]> {
    let schema = Arc::new(parse_message_type("message fixture { REQUIRED INT64 value; }").unwrap());
    let props = Arc::new(
        WriterProperties::builder()
            .set_writer_version(WriterVersion::PARQUET_1_0)
            .set_compression(codec)
            .set_dictionary_enabled(false)
            .set_statistics_enabled(EnabledStatistics::None)
            .build(),
    );
    let mut bytes = Vec::new();
    let mut writer = SerializedFileWriter::new(&mut bytes, schema, props).unwrap();
    for values in groups {
        let mut group = writer.next_row_group().unwrap();
        let mut col = group.next_column().unwrap().unwrap();
        col.typed::<Int64Type>()
            .write_batch(values, None, None)
            .unwrap();
        col.close().unwrap();
        group.close().unwrap();
    }
    let metadata = writer.close().unwrap();
    if duplicate_ordinals {
        // Re-encode trusted writer metadata with two identical declared ordinals.
        // No untrusted bytes reach a reference reader or metadata constructor.
        let groups = metadata
            .row_groups()
            .iter()
            .cloned()
            .map(|group| group.into_builder().set_ordinal(7).build().unwrap())
            .collect();
        let metadata = ParquetMetaData::new(metadata.file_metadata().clone(), groups);
        let tail = bytes.len() - 8;
        let length = u32::from_le_bytes(bytes[tail..tail + 4].try_into().unwrap()) as usize;
        let prefix = bytes[..tail - length].to_vec();
        bytes.clear();
        let mut tracked = TrackedWrite::new(&mut bytes);
        tracked.write_all(&prefix).unwrap();
        ParquetMetaDataWriter::new_with_tracked(tracked, &metadata)
            .finish()
            .unwrap();
    }
    bytes.into()
}

fn prepared(
    source: Arc<[u8]>,
    control: &mut Control,
) -> (OwnedPreparedParquet<Permit, SourceOwner>, Arc<AtomicBool>) {
    let dropped = Arc::new(AtomicBool::new(false));
    let owner = SourceOwner {
        _permit: control.reserve(source.len() as u64).unwrap(),
        dropped: Arc::clone(&dropped),
    };
    let prepared = prepare_owned(source, owner, PhysicalLimits::default(), control).unwrap();
    (prepared, dropped)
}
fn value(batch: &RecordBatch) -> Vec<i64> {
    batch
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap()
        .values()
        .to_vec()
}

#[test]
fn owned_rows_use_file_order_across_groups_not_declared_duplicate_ordinals() {
    let bytes = source(&[&[10, 11], &[20, 21, 22]], true);
    let mut control = Control::default();
    let (prepared, dropped) = prepared(bytes, &mut control);
    let mut reader = prepared.reader(&[0], 1, control.clone()).unwrap();
    let mut batches = Vec::new();
    for batch in reader.by_ref() {
        batches.push(batch.unwrap());
    }
    assert!(reader.is_complete());
    assert_eq!(reader.stats().rows, 5);
    assert_eq!(reader.stats().row_groups, 2);
    assert_eq!(
        batches
            .iter()
            .map(|b| b.first_physical_row())
            .collect::<Vec<_>>(),
        [0, 1, 2, 3, 4]
    );
    assert_eq!(
        batches
            .iter()
            .flat_map(|b| value(b.batch()))
            .collect::<Vec<_>>(),
        [10, 11, 20, 21, 22]
    );
    drop(reader);
    drop(prepared);
    assert!(
        !dropped.load(Ordering::Acquire),
        "retained batches own the source grant"
    );
    assert!(control.held() > 0);
    drop(batches);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(control.held(), 0);
}

#[test]
fn held_batch_lease_survives_reader_drop_and_explicit_raw_batch_handoff() {
    let mut control = Control::default();
    let (prepared, dropped) = prepared(source(&[&[1, 2]], false), &mut control);
    let mut reader = prepared.reader(&[0], 1, control.clone()).unwrap();
    let first = reader.next().unwrap().unwrap();
    let (batch, row, lease) = first.into_parts();
    assert_eq!(row, 0);
    drop(reader);
    drop(prepared);
    assert!(!dropped.load(Ordering::Acquire));
    assert_eq!(value(&batch), [1]);
    assert!(control.held() > 0);
    drop(batch);
    drop(lease);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(control.held(), 0);
}

#[test]
fn another_retention_permit_is_admitted_before_the_next_arrow_unit() {
    let mut control = Control::default();
    let (prepared, _) = prepared(source(&[&[1, 2, 3]], false), &mut control);
    let mut reader = prepared.reader(&[0], 1, control.clone()).unwrap();
    let first = reader.next().unwrap().unwrap();
    let before = arrow_batch_handoffs();
    control.0.lock().unwrap().fail_next_reservation = true;
    assert!(matches!(
        reader.next(),
        Some(Err(PhysicalError::Interrupted("original reservation stop")))
    ));
    assert_eq!(
        arrow_batch_handoffs(),
        before,
        "no Arrow next() before retention admission"
    );
    assert!(!reader.is_complete());
    assert!(reader.next().is_none());
    drop(reader);
    drop(prepared);
    assert!(
        control.held() > 0,
        "the prior returned batch remains covered"
    );
    drop(first);
    assert_eq!(control.held(), 0);
}

#[test]
fn retained_outputs_count_toward_the_helper_joint_limit_before_another_batch() {
    let values = (0..512).collect::<Vec<i64>>();
    let mut control = Control::default();
    let (prepared, _) = prepared(source(&[&values], false), &mut control);
    let mut reader = prepared.reader(&[0], 1, control.clone()).unwrap();
    let mut held = Vec::new();
    let mut refused = false;
    loop {
        let before = arrow_batch_handoffs();
        match reader.next() {
            Some(Ok(batch)) => held.push(batch),
            Some(Err(PhysicalError::Limit("joint-working-bytes"))) => {
                assert_eq!(arrow_batch_handoffs(), before);
                refused = true;
                break;
            }
            Some(Err(error)) => panic!("unexpected failure: {error:?}"),
            None => break,
        }
    }
    assert!(refused && !held.is_empty());
    assert!(!reader.is_complete());
    drop(reader);
    drop(prepared);
    drop(held);
    assert_eq!(control.held(), 0);
    assert!(control.0.lock().unwrap().peak <= PhysicalLimits::default().max_working_bytes + 8192);
}

#[test]
fn two_readers_share_source_metadata_but_never_consumable_state() {
    let mut control = Control::default();
    let (prepared, _) = prepared(source(&[&[5, 6], &[7]], false), &mut control);
    let mut first = prepared.reader(&[0], 2, control.clone()).unwrap();
    let mut second = prepared.reader(&[0], 1, control.clone()).unwrap();
    assert_eq!(value(first.next().unwrap().unwrap().batch()), [5, 6]);
    assert_eq!(value(second.next().unwrap().unwrap().batch()), [5]);
    assert_eq!(value(second.next().unwrap().unwrap().batch()), [6]);
    assert_eq!(first.next().unwrap().unwrap().first_physical_row(), 2);
    drop(first);
    drop(second);
    drop(prepared);
    assert_eq!(control.held(), 0);
}

#[test]
fn owned_empty_physical_projection_refuses_before_arrow() {
    let mut control = Control::default();
    let (prepared, _) = prepared(source(&[&[1]], false), &mut control);
    let before = arrow_handoffs();
    assert!(matches!(
        prepared.reader(&[], 1, control.clone()),
        Err(PhysicalError::Unsupported("owned-empty-projection"))
    ));
    assert_eq!(arrow_handoffs(), before);
    drop(prepared);
    assert_eq!(control.held(), 0);
}

#[test]
fn malformed_page_refuses_before_arrow_and_releases_working_state() {
    let mut bytes = source(&[&[1, 2]], false).to_vec();
    bytes[4] = 0xff;
    let mut control = Control::default();
    let (prepared, _) = prepared(bytes.into(), &mut control);
    let before = arrow_handoffs();
    let mut reader = prepared.reader(&[0], 1, control.clone()).unwrap();
    assert!(reader.next().unwrap().is_err());
    assert_eq!(arrow_handoffs(), before);
    assert!(reader.next().is_none());
    drop(reader);
    drop(prepared);
    assert_eq!(control.held(), 0);
}

#[test]
fn cancellation_at_every_observed_owned_checkpoint_keeps_the_original_error() {
    let bytes = source(&[&[1, 2], &[3]], false);
    let mut complete = Control::default();
    let (prepared, _) = prepared(Arc::clone(&bytes), &mut complete);
    let mut reader = prepared.reader(&[0], 1, complete.clone()).unwrap();
    for batch in reader.by_ref() {
        drop(batch.unwrap());
    }
    assert!(reader.is_complete());
    drop(reader);
    drop(prepared);
    let count = complete.checks();
    assert_eq!(complete.held(), 0);
    for ordinal in 0..count {
        let mut control = Control::default();
        control.0.lock().unwrap().cancel_at = Some(ordinal);
        let owner = control.reserve(bytes.len() as u64).unwrap();
        let result = prepare_owned(
            Arc::clone(&bytes),
            owner,
            PhysicalLimits::default(),
            &mut control,
        );
        let failure = match result {
            Err(error) => Some(error),
            Ok(prepared) => match prepared.reader(&[0], 1, control.clone()) {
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
                Some(PhysicalError::Interrupted("original source checkpoint"))
            ),
            "checkpoint {ordinal}"
        );
        assert_eq!(control.held(), 0, "checkpoint {ordinal}");
    }
}

#[test]
fn owned_reader_and_its_leased_batches_are_send_with_send_sync_owners() {
    fn send<T: Send>() {}
    send::<OwnedBatches<Control, Permit, SourceOwner>>();
    send::<OwnedPhysicalBatch<Permit, Permit, SourceOwner>>();
}

#[test]
fn independent_allocator_peak_covers_retained_cross_group_batches_and_owner_arcs() {
    let bytes = source(&[&[10, 11], &[20, 21]], false);
    let mut control = Control::default();
    // Initialize the pre-existing test ledger before the allocation epoch.
    // On macOS, Mutex lazily allocates its backing pthread mutex on first lock
    // and retains it until this outer Control drops after the epoch.
    assert_eq!(control.held(), 0);
    let ((), allocations) = crate::adversarial::count_allocations(|| {
        let (prepared, dropped) = prepared(Arc::clone(&bytes), &mut control);
        let mut reader = prepared.reader(&[0], 1, control.clone()).unwrap();
        // The holding Vec is a caller allocation, so pay it separately before
        // construction rather than assigning it to the helper's lease.
        let caller_bytes =
            (4 * size_of::<OwnedPhysicalBatch<Permit, Permit, SourceOwner>>()) as u64;
        let caller = control.reserve(caller_bytes).unwrap();
        let mut held = Vec::new();
        held.try_reserve_exact(4).unwrap();
        assert_eq!(held.capacity(), 4);
        for batch in reader.by_ref() {
            held.push(batch.unwrap());
        }
        assert!(reader.is_complete());
        drop(reader);
        drop(prepared);
        assert!(!dropped.load(Ordering::Acquire));
        drop(held);
        drop(caller);
        assert!(dropped.load(Ordering::Acquire));
        drop(dropped);
        assert_eq!(control.held(), 0);
    });
    let peak = control.0.lock().unwrap().peak;
    assert!(allocations.calls > 0);
    assert!(
        allocations.peak_requested_bytes as u64 <= peak,
        "allocator {allocations:?}; reservation peak {peak}"
    );
    assert_eq!(allocations.live_requested_bytes, 0, "{allocations:?}");
    assert_eq!(
        allocations.unmatched_deallocation_bytes, 0,
        "{allocations:?}"
    );
    assert_eq!(control.held(), 0);
}

#[test]
fn empty_file_owned_and_borrowed_routes_finish_without_an_arrow_constructor() {
    let bytes = source(&[], false);
    let mut control = Control::default();
    let borrowed =
        crate::physical::prepare(bytes.as_ref(), PhysicalLimits::default(), &mut control).unwrap();
    let before = arrow_handoffs();
    let borrowed_stats = borrowed
        .visit_batches(&[0], 1, &mut control, |_, _| {
            panic!("an empty file cannot yield a batch")
        })
        .unwrap();
    assert_eq!(
        (
            borrowed_stats.rows,
            borrowed_stats.row_groups,
            borrowed_stats.batches
        ),
        (0, 0, 0)
    );
    drop(borrowed);
    let (prepared, dropped) = prepared(bytes, &mut control);
    let mut reader = prepared.reader(&[0], 1, control.clone()).unwrap();
    assert!(reader.next().is_none());
    assert!(reader.is_complete());
    assert_eq!(
        (
            reader.stats().rows,
            reader.stats().row_groups,
            reader.stats().batches
        ),
        (0, 0, 0)
    );
    assert_eq!(reader.stats().work_steps, borrowed_stats.work_steps);
    assert_eq!(arrow_handoffs(), before);
    drop(reader);
    drop(prepared);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(control.held(), 0);
}

#[test]
fn owned_gzip_requires_explicit_opt_in_and_keeps_original_batch_lease() {
    let bytes = source_with_codec(
        &[&[11, 22, 33]],
        false,
        Compression::GZIP(Default::default()),
    );
    let mut control = Control::default();
    let standard =
        prepare_owned(bytes.clone(), (), PhysicalLimits::default(), &mut control).unwrap();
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
    let prepared = super::prepare_owned_with_options(
        bytes,
        (),
        PhysicalLimits::default(),
        super::super::PhysicalOptions::gzip_pages(),
        &mut control,
    )
    .unwrap();
    let mut cursor = prepared.reader(&[0], 2, control.clone()).unwrap();
    let first = cursor.next().unwrap().unwrap();
    let (batch, _, lease) = first.into_parts();
    assert_eq!(value(&batch), vec![11, 22]);
    drop(batch);
    let second = cursor.next().unwrap().unwrap();
    assert_eq!(value(second.batch()), vec![33]);
    drop(second);
    assert!(cursor.next().is_none());
    assert!(cursor.is_complete());
    drop(cursor);
    drop(prepared);
    assert!(control.held() > 0);
    drop(lease);
    assert_eq!(control.held(), 0);
}
