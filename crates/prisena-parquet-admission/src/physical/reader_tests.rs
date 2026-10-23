use super::super::prepare;
use super::*;
use parquet::basic::Compression;
use parquet::data_type::{ByteArray, ByteArrayType, Int64Type};
use parquet::file::properties::{EnabledStatistics, WriterProperties, WriterVersion};
use parquet::file::writer::SerializedFileWriter;
use parquet::schema::parser::parse_message_type;
use std::cell::Cell;
use std::rc::Rc;

struct Permit {
    live: Rc<Cell<u64>>,
    bytes: u64,
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.live.set(self.live.get() - self.bytes);
    }
}
#[derive(Default)]
struct Control {
    live: Rc<Cell<u64>>,
    peak: u64,
}
impl PhysicalControl for Control {
    type Error = &'static str;
    type Permit = Permit;
    fn checkpoint(&mut self) -> std::result::Result<(), Self::Error> {
        Ok(())
    }
    fn reserve(&mut self, bytes: u64) -> std::result::Result<Permit, Self::Error> {
        let live = self.live.get() + bytes;
        self.live.set(live);
        self.peak = self.peak.max(live);
        Ok(Permit {
            live: Rc::clone(&self.live),
            bytes,
        })
    }
}
fn properties() -> Arc<WriterProperties> {
    Arc::new(
        WriterProperties::builder()
            .set_writer_version(WriterVersion::PARQUET_1_0)
            .set_compression(Compression::UNCOMPRESSED)
            .set_dictionary_enabled(false)
            .set_statistics_enabled(EnabledStatistics::None)
            .build(),
    )
}
fn string_map(
    keys: &[&str],
    key_def: &[i16],
    key_rep: &[i16],
    values: &[&str],
    value_def: &[i16],
    value_rep: &[i16],
) -> Vec<u8> {
    let schema = Arc::new(parse_message_type("message fixture { OPTIONAL group m (MAP) { REPEATED group key_value { REQUIRED BINARY key (UTF8); OPTIONAL BINARY value (UTF8); } } }").unwrap());
    let mut bytes = Vec::new();
    let mut writer = SerializedFileWriter::new(&mut bytes, schema, properties()).unwrap();
    let mut group = writer.next_row_group().unwrap();
    for (data, def, rep) in [(keys, key_def, key_rep), (values, value_def, value_rep)] {
        let mut column = group.next_column().unwrap().unwrap();
        let data = data
            .iter()
            .map(|value| ByteArray::from(value.as_bytes().to_vec()))
            .collect::<Vec<_>>();
        column
            .typed::<ByteArrayType>()
            .write_batch(&data, Some(def), Some(rep))
            .unwrap();
        column.close().unwrap();
    }
    assert!(group.next_column().unwrap().is_none());
    group.close().unwrap();
    writer.close().unwrap();
    bytes
}
fn optional_struct(left: i16, right: i16) -> Vec<u8> {
    let schema = Arc::new(
        parse_message_type(
            "message fixture { OPTIONAL group s { OPTIONAL INT64 a; OPTIONAL INT64 b; } }",
        )
        .unwrap(),
    );
    let mut bytes = Vec::new();
    let mut writer = SerializedFileWriter::new(&mut bytes, schema, properties()).unwrap();
    let mut group = writer.next_row_group().unwrap();
    for level in [left, right] {
        let mut column = group.next_column().unwrap().unwrap();
        column
            .typed::<Int64Type>()
            .write_batch(&[], Some(&[level]), None)
            .unwrap();
        column.close().unwrap();
    }
    group.close().unwrap();
    writer.close().unwrap();
    bytes
}
#[test]
fn individually_valid_map_columns_with_different_entry_or_container_presence_stop_before_arrow() {
    let cases = [
        string_map(&["a", "b"], &[2, 2], &[0, 1], &["v"], &[3], &[0]),
        string_map(&[], &[0], &[0], &[], &[1], &[0]),
        string_map(&[], &[1], &[0], &["v"], &[3], &[0]),
    ];
    for bytes in cases {
        let mut control = Control::default();
        let prepared = prepare(&bytes, PhysicalLimits::default(), &mut control).unwrap();
        let held = control.live.get();
        let before = arrow_handoffs();
        let result = prepared.visit_batches(&[0, 1], 16, &mut control, |_, _| Ok(()));
        assert!(
            matches!(
                result,
                Err(PhysicalError::Invalid(
                    "map-entry-count" | "map-entry-presence"
                ))
            ),
            "{result:?}"
        );
        assert_eq!(arrow_handoffs(), before);
        assert_eq!(control.live.get(), held);
        drop(prepared);
        assert_eq!(control.live.get(), 0);
    }
}
#[test]
fn individually_valid_optional_struct_columns_must_agree_on_parent_presence_before_arrow() {
    let bytes = optional_struct(0, 1);
    let mut control = Control::default();
    let prepared = prepare(&bytes, PhysicalLimits::default(), &mut control).unwrap();
    let before = arrow_handoffs();
    let result = prepared.visit_batches(&[0, 1], 16, &mut control, |_, _| Ok(()));
    assert!(
        matches!(
            result,
            Err(PhysicalError::Invalid("shared-struct-presence"))
        ),
        "{result:?}"
    );
    assert_eq!(arrow_handoffs(), before);
    drop(prepared);
    assert_eq!(control.live.get(), 0);
}
#[test]
fn visitor_errors_survive_arrow_and_scopes_drain_before_a_fresh_retry() {
    let bytes = string_map(&["a"], &[2], &[0], &["v"], &[3], &[0]);
    let mut control = Control::default();
    let prepared = prepare(&bytes, PhysicalLimits::default(), &mut control).unwrap();
    let baseline = control.live.get();
    let before = arrow_handoffs();
    let result = prepared.visit_batches(&[0, 1], 1, &mut control, |_, _| {
        Err("original-visitor-error")
    });
    assert!(matches!(
        result,
        Err(PhysicalError::Interrupted("original-visitor-error"))
    ));
    assert!(arrow_handoffs() > before);
    assert_eq!(control.live.get(), baseline);
    let stats = prepared
        .visit_batches(&[0, 1], 1, &mut control, |batch, _| {
            assert_eq!(batch.num_rows(), 1);
            Ok(())
        })
        .unwrap();
    assert_eq!((stats.rows, stats.batches, stats.row_groups), (1, 1, 1));
    assert_eq!(control.live.get(), baseline);
    assert!(stats.peak_working_bytes_upper_bound >= control.live.get());
    drop(prepared);
    assert_eq!(control.live.get(), 0);
}

#[test]
fn metadata_only_view_and_column_loader_share_the_checked_arrow_handoff() {
    let bytes = string_map(&["a"], &[2], &[0], &["v"], &[3], &[0]);
    let mut control = Control::default();
    let prepared = prepare(&bytes, PhysicalLimits::default(), &mut control).unwrap();
    let baseline = control.live.get();
    let expected = prepared
        .visit_batches(&[0, 1], 1, &mut control, |_, _| Ok(()))
        .unwrap();
    let view = prepared.view();
    let mut state = ReadState::new(&view, &[0, 1], 1, &mut control).unwrap();
    let before = arrow_handoffs();
    let mut loads = 0;
    let mut group = state
        .open_group_with(&view, 0, 0, &mut control, |chunk, text, limits, control| {
            loads += 1;
            pages::scan_column(&bytes, chunk, text, limits, control)
        })
        .unwrap();
    assert_eq!(loads, 2);
    assert_eq!(arrow_handoffs(), before + 1);
    while let Some(batch) = state.next_in_group(&mut group, &mut control).unwrap() {
        assert_eq!(batch.num_rows(), 1);
    }
    assert_eq!(state.finish(&view, &mut control).unwrap(), expected);
    drop(group);
    drop(state);
    assert_eq!(control.live.get(), baseline);

    let mut state = ReadState::new(&view, &[0, 1], 1, &mut control).unwrap();
    let before = arrow_handoffs();
    let failure = state.open_group_with(&view, 0, 0, &mut control, |_, _, _, _| {
        Err(PhysicalError::Interrupted("original column loader stop"))
    });
    assert!(matches!(
        failure,
        Err(PhysicalError::Interrupted("original column loader stop"))
    ));
    assert_eq!(arrow_handoffs(), before);
    drop(state);
    assert_eq!(control.live.get(), baseline);
    drop(prepared);
    assert_eq!(control.live.get(), 0);
}
