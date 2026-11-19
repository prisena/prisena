//! Real Avro adapter/runtime/Host checks over disposable leaf-generated files.
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use datafusion::arrow::array::{
    Array, BinaryArray, BooleanArray, Date32Array, Decimal128Array, DictionaryArray,
    FixedSizeBinaryArray, Int32Array, Int64Array, ListArray, MapArray, StringArray, StructArray,
    TimestampMicrosecondArray, UnionArray,
};
use datafusion::arrow::datatypes::Int32Type;
use datafusion::arrow::record_batch::RecordBatch;
use prisena_model::document::{
    BYTE_WINDOW_BYTES, Block, DocumentBytesWindowV1, DocumentPageResultV1, DocumentRowsHeaderV1,
    OpenDocumentResultV1,
};
use prisena_plugin_avro::test_support::{
    AvroInspection, AvroOpenBudget, inspect, ocf, rich_avro_bytes,
};
use prisena_plugin_harness::decode_frame;
use serde_json::json;

use crate::host_query_tests::plugin_test_support::{HostedPlugin, failure_code, rows};

static NEXT_SOURCE: AtomicU64 = AtomicU64::new(1);

struct Source {
    directory: PathBuf,
    path: PathBuf,
    bytes: Vec<u8>,
}

impl Source {
    fn new(bytes: Vec<u8>) -> Self {
        let directory = std::env::temp_dir().join(format!(
            "prisena-avro-host-{}-{}",
            std::process::id(),
            NEXT_SOURCE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("source.avro");
        std::fs::write(&path, &bytes).unwrap();
        Self {
            directory,
            path,
            bytes,
        }
    }

    fn rich(rows: u32, per_block: u32) -> Self {
        Self::new(rich_avro_bytes(rows, per_block, "deflate").unwrap())
    }

    fn open(&self, hosted: &HostedPlugin) -> (String, OpenDocumentResultV1) {
        let (session, bytes) = hosted.open_file("avro.open.v1", &self.path, b"{}").unwrap();
        let document: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
        document.validate().unwrap();
        assert!(document.overview.query_tables.is_empty());
        assert_eq!(document.overview.file_size, Some(self.bytes.len() as u64));
        (session, document)
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

pub(super) fn assert_rich_rows(batches: &[RecordBatch], expected_ids: &[i64]) {
    let mut ids = Vec::new();
    for batch in batches {
        assert_eq!(batch.num_columns(), 15);
        let id = batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        let label = batch
            .column(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        let active = batch
            .column(2)
            .as_any()
            .downcast_ref::<BooleanArray>()
            .unwrap();
        let amount = batch
            .column(3)
            .as_any()
            .downcast_ref::<Decimal128Array>()
            .unwrap();
        let observed = batch
            .column(4)
            .as_any()
            .downcast_ref::<TimestampMicrosecondArray>()
            .unwrap();
        let day = batch
            .column(5)
            .as_any()
            .downcast_ref::<Date32Array>()
            .unwrap();
        let payload = batch
            .column(6)
            .as_any()
            .downcast_ref::<BinaryArray>()
            .unwrap();
        let code = batch
            .column(7)
            .as_any()
            .downcast_ref::<FixedSizeBinaryArray>()
            .unwrap();
        let category = batch
            .column(8)
            .as_any()
            .downcast_ref::<DictionaryArray<Int32Type>>()
            .unwrap();
        let category_symbols = category
            .values()
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        let values = batch
            .column(9)
            .as_any()
            .downcast_ref::<ListArray>()
            .unwrap();
        let tags = batch
            .column(10)
            .as_any()
            .downcast_ref::<MapArray>()
            .unwrap();
        let nested = batch
            .column(11)
            .as_any()
            .downcast_ref::<StructArray>()
            .unwrap();
        let nested_n = nested
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        let nested_s = nested
            .column(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        let choice = batch
            .column(12)
            .as_any()
            .downcast_ref::<UnionArray>()
            .unwrap();
        let empty = batch
            .column(13)
            .as_any()
            .downcast_ref::<StructArray>()
            .unwrap();
        let maybe_empty = batch
            .column(14)
            .as_any()
            .downcast_ref::<StructArray>()
            .unwrap();
        assert_eq!(empty.len(), batch.num_rows());
        assert_eq!(maybe_empty.len(), batch.num_rows());
        for row in 0..batch.num_rows() {
            let id = id.value(row);
            ids.push(id);
            assert_eq!(label.value(row), format!("row-{id} · 测试"));
            assert_eq!(active.is_null(row), id % 3 == 0);
            if id % 3 != 0 {
                assert_eq!(active.value(row), id % 2 == 0);
            }
            assert_eq!(amount.value(row), i128::from(id * 123 - 500_000));
            assert_eq!(observed.value(row), 1_735_689_600_000_000 + id * 1_000_001);
            assert_eq!(day.value(row), 20_089 + (id % 31) as i32);
            assert_eq!(payload.value(row), [id as u8, (id >> 8) as u8, 0, 255]);
            assert_eq!(code.value(row), [b'P', b'R', (id >> 8) as u8, id as u8]);
            // Query kernels may rebuild dictionary order. Its local key is
            // not the Avro enum ordinal; the referenced symbol is the value.
            assert!(!category.is_null(row), "category row is null for ID {id}");
            let category_key = usize::try_from(category.keys().value(row))
                .expect("category dictionary key is nonnegative");
            assert!(
                category_key < category_symbols.len(),
                "category dictionary key is in range"
            );
            assert!(
                !category_symbols.is_null(category_key),
                "category dictionary value is null for ID {id}"
            );
            assert_eq!(
                category_symbols.value(category_key),
                ["A", "B", "C"][(id % 3) as usize],
                "category symbol for row ID {id}"
            );
            let array = values.value(row);
            let array = array.as_any().downcast_ref::<Int64Array>().unwrap();
            assert_eq!(
                array.values().as_ref(),
                if id % 7 == 0 {
                    vec![]
                } else {
                    vec![id, id * 2, id * 3]
                }
            );
            assert_eq!(tags.value_length(row), 2);
            assert_eq!(nested_n.value(row), -id);
            assert_eq!(nested_s.value(row), format!("nested-{id}"));
            let child = choice.child(choice.type_id(row));
            let offset = choice.value_offset(row);
            if id % 2 == 0 {
                assert_eq!(
                    child
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap()
                        .value(offset),
                    id * 10
                );
            } else {
                assert_eq!(
                    child
                        .as_any()
                        .downcast_ref::<StringArray>()
                        .unwrap()
                        .value(offset),
                    format!("choice-{id}")
                );
            }
            assert!(!empty.is_null(row));
            assert_eq!(maybe_empty.is_null(row), id % 2 == 0);
        }
    }
    assert_eq!(ids, expected_ids);
}

// Exercise the same rich-row assertion used after Preview and Query, with
// valid dictionary encoding whose local keys differ from Avro symbol ordinals.
fn rich_rows_with_permuted_category_dictionary() -> Vec<RecordBatch> {
    let source = Source::rich(3, 2);
    let hosted = HostedPlugin::start("avro");
    let (session, _) = source.open(&hosted);
    #[cfg(feature = "query")]
    let frame = hosted.function_query("avro.query", &session, "SELECT * FROM data ORDER BY id");
    #[cfg(not(feature = "query"))]
    let frame = hosted
        .live_read(
            "avro.preview.v1",
            &session,
            json!({"request":{},"offset":0,"limit":3}),
        )
        .unwrap();
    let (_, _, batches) = decode_frame(&frame);
    batches
        .into_iter()
        .map(|batch| {
            let category = batch
                .column(8)
                .as_any()
                .downcast_ref::<DictionaryArray<Int32Type>>()
                .unwrap();
            let original = category
                .values()
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            let keys = category
                .keys()
                .iter()
                .map(|key| {
                    key.map(|key| match original.value(key as usize) {
                        "A" => 1,
                        "B" => 2,
                        "C" => 0,
                        value => panic!("unexpected fixture category: {value}"),
                    })
                })
                .collect::<Vec<_>>();
            let permuted = DictionaryArray::<Int32Type>::try_new(
                Int32Array::from(keys),
                Arc::new(StringArray::from(vec!["C", "A", "B"])),
            )
            .unwrap();
            let mut columns = batch.columns().to_vec();
            columns[8] = Arc::new(permuted);
            RecordBatch::try_new(batch.schema(), columns).unwrap()
        })
        .collect()
}

#[test]
fn rich_row_assertions_accept_permuted_enum_dictionary_keys() {
    let batches = rich_rows_with_permuted_category_dictionary();
    let category = batches[0]
        .column(8)
        .as_any()
        .downcast_ref::<DictionaryArray<Int32Type>>()
        .unwrap();
    assert_eq!(
        category.keys().value(0),
        2,
        "ID1 is B, now at dictionary key2"
    );
    assert_rich_rows(&batches, &[1, 2, 3]);
}

fn rich_rows_with_corrupt_category_value(value: Option<&str>) -> Vec<RecordBatch> {
    let mut batches = rich_rows_with_permuted_category_dictionary();
    let first = &batches[0];
    let category = first
        .column(8)
        .as_any()
        .downcast_ref::<DictionaryArray<Int32Type>>()
        .unwrap();
    let corrupt = DictionaryArray::<Int32Type>::try_new(
        category.keys().clone(),
        Arc::new(StringArray::from(vec![Some("C"), Some("A"), value])),
    )
    .unwrap();
    let mut columns = first.columns().to_vec();
    columns[8] = Arc::new(corrupt);
    batches[0] = RecordBatch::try_new(first.schema(), columns).unwrap();
    batches
}

#[test]
#[should_panic(expected = "category symbol for row ID")]
fn rich_row_assertions_reject_wrong_enum_symbol_after_key_remapping() {
    let batches = rich_rows_with_corrupt_category_value(Some("wrong-symbol"));
    assert_rich_rows(&batches, &[1, 2, 3]);
}

#[test]
#[should_panic(expected = "category dictionary value is null")]
fn rich_row_assertions_reject_null_enum_symbol_after_key_remapping() {
    let batches = rich_rows_with_corrupt_category_value(None);
    assert_rich_rows(&batches, &[1, 2, 3]);
}

fn inspection(bytes: &[u8]) -> AvroInspection {
    inspect(
        &mut Cursor::new(bytes),
        bytes.len() as u64,
        &AvroOpenBudget::default(),
        &mut || Ok(()),
    )
    .unwrap()
}

pub(super) fn assert_block_views(
    hosted: &HostedPlugin,
    session: &str,
    stored: &[u8],
    first_request: serde_json::Value,
) {
    let captured = inspection(stored);
    let plain = rich_avro_bytes(3, 2, "null").unwrap();
    let decoded = inspection(&plain);
    assert_eq!(captured.blocks.len(), 2);
    for (index, (block, raw)) in captured.blocks.iter().zip(&decoded.blocks).enumerate() {
        let request = if index == 0 {
            first_request.clone()
        } else {
            json!({"block":block.ordinal,"detail":true})
        };
        let detail = hosted
            .live_read("avro.block-bytes.v1", session, request)
            .unwrap();
        let detail: DocumentPageResultV1 = serde_json::from_slice(&detail).unwrap();
        detail.validate().unwrap();
        assert_eq!(detail.page.id, format!("block-{}", block.ordinal));
        assert!(detail.page.detail.is_none());
        let views = detail
            .page
            .blocks
            .iter()
            .find_map(|b| match b {
                Block::Bytes { views, .. } => Some(views),
                _ => None,
            })
            .unwrap();
        assert_eq!(views.len(), 2);
        assert_eq!(views[0].file_offset, Some(block.offset));
        assert!(views[1].file_offset.is_none());
        for (view, expected) in [
            (
                "stored",
                &stored[block.offset as usize..block.sync_offset as usize + 16],
            ),
            (
                "decoded",
                &plain[raw.payload_offset as usize..raw.sync_offset as usize],
            ),
        ] {
            let bytes = hosted
                .live_read(
                    "avro.block-bytes.v1",
                    session,
                    json!({"request":{"block":block.ordinal,"view":view},"window":0}),
                )
                .unwrap();
            let window: DocumentBytesWindowV1 = serde_json::from_slice(&bytes).unwrap();
            window.validate().unwrap();
            assert_eq!(window.window, 0);
            assert_eq!(window.length, expected.len() as u64);
            assert_eq!(
                window.hex,
                prisena_model::document::hex_of(
                    &expected[..expected.len().min(BYTE_WINDOW_BYTES as usize)]
                )
            );
        }
    }
}

#[test]
fn avro_host_preview_keeps_dense_union_across_decoder_batches() {
    let source = Source::rich(1025, 1024);
    let hosted = HostedPlugin::start("avro");
    let (session, open) = source.open(&hosted);
    assert!(
        open.overview
            .query_columns
            .iter()
            .any(|name| name == "nested.n")
    );
    assert!(
        open.overview
            .query_columns
            .iter()
            .any(|name| name == "nested.s")
    );
    let bytes = hosted
        .live_read(
            "avro.preview.v1",
            &session,
            json!({"request":{},"offset":1023,"limit":2}),
        )
        .unwrap();
    let (header, _, batches) = decode_frame(&bytes);
    let header: DocumentRowsHeaderV1 = serde_json::from_value(header).unwrap();
    header.validate().unwrap();
    assert_eq!(
        (header.offset, header.total, header.retained_rows),
        (1023, Some(1025), 2)
    );
    assert_rich_rows(&batches, &[1024, 1025]);
    let tail = hosted
        .live_read(
            "avro.preview.v1",
            &session,
            json!({"request":{},"offset":2000,"limit":2}),
        )
        .unwrap();
    let (header, _, batches) = decode_frame(&tail);
    assert_eq!(header["offset"], 1025);
    assert_eq!(header["retainedRows"], 0);
    assert_eq!(rows(&batches), 0);
}

#[cfg(feature = "query")]
#[test]
fn avro_host_query_keeps_dense_union_across_decoder_batches() {
    let source = Source::rich(1025, 1024);
    let hosted = HostedPlugin::start("avro");
    let (session, _) = source.open(&hosted);
    let frame = hosted.function_query(
        "avro.query",
        &session,
        "SELECT * FROM data WHERE id >= 1023 ORDER BY id",
    );
    let (_, _, batches) = decode_frame(&frame);
    assert_rich_rows(&batches, &[1023, 1024, 1025]);
}

#[test]
fn avro_host_live_reads_refuse_change_but_retained_schema_survives() {
    let source = Source::rich(3, 2);
    let hosted = HostedPlugin::start("avro");
    let (session, _) = source.open(&hosted);
    let schema = hosted.project("avro.schema.v1", &session, b"{}");
    let blocks = hosted.project("avro.blocks.v1", &session, b"{}");
    std::fs::write(&source.path, b"changed source").unwrap();
    assert_eq!(hosted.project("avro.schema.v1", &session, b"{}"), schema);
    assert_eq!(hosted.project("avro.blocks.v1", &session, b"{}"), blocks);
    for (operation, request) in [
        (
            "avro.preview.v1",
            json!({"request":{},"offset":0,"limit":2}),
        ),
        (
            "avro.block-bytes.v1",
            json!({"request":{"block":0,"view":"stored"},"window":0}),
        ),
        (
            "avro.block-bytes.v1",
            json!({"request":{"block":0,"view":"decoded"},"window":0}),
        ),
    ] {
        let error = hosted.live_read(operation, &session, request).unwrap_err();
        assert_eq!(failure_code(&error).as_deref(), Some("sourceChanged"));
    }
    #[cfg(feature = "query")]
    {
        let query =
            hosted.submit_function_query("avro.query", &session, "SELECT SUM(id) FROM data");
        let error = hosted.wait_terminal(&query);
        assert_eq!(failure_code(&error).as_deref(), Some("sourceChanged"));
    }
}

#[test]
fn avro_host_recursive_writer_keeps_open_and_retained_schema() {
    let bytes = ocf(
        r#"{"type":"record","name":"Node","fields":[{"name":"next","type":["null","Node"]}]}"#,
        "null",
        &[],
    );
    let source = Source::new(bytes);
    let hosted = HostedPlugin::start("avro");
    let (session, open) = source.open(&hosted);
    assert!(open.overview.query_columns.is_empty());
    assert!(
        open.overview
            .warnings
            .iter()
            .any(|warning| warning.contains("recursive"))
    );
    let schema: DocumentPageResultV1 =
        serde_json::from_value(hosted.project("avro.schema.v1", &session, b"{}")).unwrap();
    schema.validate().unwrap();
    let error = hosted
        .live_read(
            "avro.preview.v1",
            &session,
            json!({"request":{},"offset":0,"limit":2}),
        )
        .unwrap_err();
    assert_eq!(failure_code(&error).as_deref(), Some("avroReadFailed"));
}
