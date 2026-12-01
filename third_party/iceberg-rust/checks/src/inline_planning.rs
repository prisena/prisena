//! Trusted-fixture differential test of same-task official planning only.
//! Original P/W/alias/native grants are separate; no product capability is made.
use super::checked_metadata_reader::CheckedCatalog;
use super::exact_snapshot_query::{
    SNAPSHOT_ID, build_fixture, build_v1_fixture, cache_disabled_static_table, freeze_fixture,
};
use futures::TryStreamExt;

use iceberg::table::Table;
use iceberg::{Runtime, TableIdent};
use std::sync::Arc;

#[test]
fn inline_official_v1_v2_plans_match_async_deletes_rename_and_use_no_core_task() {
    let fixtures = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    for v1 in [false, true] {
        let fixture = if v1 {
            fixtures.block_on(build_v1_fixture())
        } else {
            fixtures.block_on(build_fixture())
        };
        let inventory = freeze_fixture(fixture._temp.path());
        let reader = Arc::new(CheckedCatalog::trusted_fixture(&inventory));
        let data_only = inventory.data_only();
        let entered = fixtures.enter();
        let oracle = cache_disabled_static_table(
            fixture.metadata.clone(),
            TableIdent::from_strs(["probe", "oracle"]).unwrap(),
            data_only.file_io(),
        );
        let mut expected = fixtures.block_on(async {
            oracle
                .scan()
                .snapshot_id(SNAPSHOT_ID)
                .select(["id", "region"])
                .with_metadata_reader(reader.clone())
                .build()
                .unwrap()
                .plan_files()
                .await
                .unwrap()
                .try_collect::<Vec<_>>()
                .await
                .unwrap()
        });
        drop(entered);
        // This runtime is never driven during the inline call. Any queued
        // planner task would remain observable and could not supply a result.
        let undriven = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let table = Table::builder()
            .metadata(fixture.metadata)
            .identifier(TableIdent::from_strs(["probe", "inline"]).unwrap())
            .file_io(data_only.file_io())
            .runtime(Runtime::new(&undriven))
            .readonly(true)
            .disable_cache()
            .build()
            .unwrap();
        let scan = table
            .scan()
            .snapshot_id(SNAPSHOT_ID)
            .select(["id", "region"])
            .build()
            .unwrap();
        let before = reader.counts();
        let mut actual = scan.plan_files_inline(reader.as_ref()).unwrap();
        let after = reader.counts();
        assert_eq!(after.0 - before.0, 1);
        assert!(after.1 > before.1);
        expected.sort_by(|a, b| a.data_file_path().cmp(b.data_file_path()));
        actual.sort_by(|a, b| a.data_file_path().cmp(b.data_file_path()));
        assert_eq!(actual, expected);
        assert_eq!(undriven.metrics().num_alive_tasks(), 0);
        assert_eq!(data_only.reads(), 0);
        assert_eq!(data_only.denied_reads(), 0, "no raw metadata fallback");
    }
}

// Trusted writer bytes are fully decoded before the tested route runs. This
// oracle verifies official transformations/routing only: it grants no native
// decoder, allocation, source, or alias-retention admission.
#[derive(Clone, Debug)]
struct TrustedPhysicalFile {
    extent: u64,
    parquet_schema: Arc<parquet::schema::types::SchemaDescriptor>,
    arrow_schema: arrow_schema::SchemaRef,
    batches: Vec<(arrow_array::RecordBatch, u64)>,
}
#[derive(Debug)]
struct TrustedPhysical {
    files: std::collections::BTreeMap<String, TrustedPhysicalFile>,
    calls: std::sync::Mutex<Vec<(String, iceberg::spec::DataContentType)>>,
    expected: arrow_schema::SchemaRef,
    owner: Arc<()>,
}
impl TrustedPhysical {
    fn from_fixture(inventory: &crate::frozen_storage::FrozenInventory) -> Self {
        use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
        let files = inventory
            .fixture_entries()
            .iter()
            .filter(|(path, _)| path.ends_with(".parquet"))
            .map(|(path, bytes)| {
                let builder = ParquetRecordBatchReaderBuilder::try_new(bytes.clone()).unwrap();
                let parquet_schema = builder.metadata().file_metadata().schema_descr_ptr();
                let arrow_schema = builder.schema().clone();
                let mut row_base = 0;
                let batches = builder
                    .with_batch_size(1)
                    .build()
                    .unwrap()
                    .map(|batch| {
                        let batch = batch.unwrap();
                        let base = row_base;
                        row_base += batch.num_rows() as u64;
                        (batch, base)
                    })
                    .collect();
                (
                    path.clone(),
                    TrustedPhysicalFile {
                        extent: bytes.len() as u64,
                        parquet_schema,
                        arrow_schema,
                        batches,
                    },
                )
            })
            .collect();
        let fields = inventory
            .fixture_entries()
            .iter()
            .filter(|(path, _)| path.ends_with(".parquet"))
            .find_map(|(_, bytes)| {
                let builder = ParquetRecordBatchReaderBuilder::try_new(bytes.clone()).unwrap();
                builder
                    .schema()
                    .fields()
                    .iter()
                    .find(|field| field.name() == "id")
                    .cloned()
            })
            .unwrap();
        Self {
            files,
            calls: Default::default(),
            expected: Arc::new(arrow_schema::Schema::new(vec![fields])),
            owner: Arc::new(()),
        }
    }
}
impl iceberg::arrow::CheckedParquetReader for TrustedPhysical {
    fn open(
        &self,
        path: &str,
        extent: u64,
        role: iceberg::spec::DataContentType,
        key_metadata: Option<&[u8]>,
        _: &iceberg::arrow::ScanMetrics,
    ) -> iceberg::Result<iceberg::arrow::CheckedParquetFile> {
        assert!(key_metadata.is_none());
        let file = self.files.get(path).ok_or_else(|| {
            iceberg::Error::new(
                iceberg::ErrorKind::DataInvalid,
                "trusted physical fixture missing",
            )
        })?;
        assert_eq!(extent, file.extent);
        self.calls.lock().unwrap().push((path.to_owned(), role));
        Ok(iceberg::arrow::CheckedParquetFile {
            parquet_schema: file.parquet_schema.clone(),
            arrow_schema: file.arrow_schema.clone(),
            schema_owner: self.owner.clone(),
            batches: Box::pin(futures::stream::iter(file.batches.clone().into_iter().map(
                |(batch, first_physical_row)| {
                    Ok(iceberg::arrow::CheckedPhysicalBatch {
                        batch,
                        first_physical_row,
                    })
                },
            ))),
        })
    }
    fn expected_schema(&self) -> &arrow_schema::SchemaRef {
        &self.expected
    }
    fn refusal(&self, _: iceberg::arrow::CheckedReadRefusal) -> iceberg::Error {
        iceberg::Error::new(
            iceberg::ErrorKind::FeatureUnsupported,
            "checked fixture profile refused",
        )
    }
}
fn ids(batches: &[arrow_array::RecordBatch]) -> Vec<i64> {
    let mut ids = batches
        .iter()
        .flat_map(|batch| {
            batch
                .column(0)
                .as_any()
                .downcast_ref::<arrow_array::Int64Array>()
                .unwrap()
                .values()
                .to_vec()
        })
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids
}
#[test]
fn inline_checked_pipeline_uses_official_deletes_projection_and_physical_positions_without_tasks() {
    use iceberg::expr::Reference;
    use iceberg::spec::{DataContentType, Datum};
    use std::future::Future;
    use std::task::{Context, Poll, Waker};
    let fixtures = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    for v1 in [false, true] {
        let fixture = if v1 {
            fixtures.block_on(build_v1_fixture())
        } else {
            fixtures.block_on(build_fixture())
        };
        let inventory = freeze_fixture(fixture._temp.path());
        let metadata = Arc::new(CheckedCatalog::trusted_fixture(&inventory));
        let physical = Arc::new(TrustedPhysical::from_fixture(&inventory));
        // No FileIO entry is available during the selected route. The injected
        // callbacks contain pre-decoded fixture products only.
        let denied = crate::frozen_storage::FrozenInventory::new(Default::default());
        let undriven = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let table = Table::builder()
            .metadata(fixture.metadata)
            .identifier(TableIdent::from_strs(["probe", "checked_inline"]).unwrap())
            .file_io(denied.file_io())
            .runtime(Runtime::new(&undriven))
            .readonly(true)
            .disable_cache()
            .build()
            .unwrap();
        for filtered in [false, true] {
            let builder = table.scan().snapshot_id(SNAPSHOT_ID).select(["id"]);
            let builder = if filtered {
                builder.with_filter(Reference::new("id").greater_than_or_equal_to(Datum::long(2)))
            } else {
                builder
            };
            let scan = builder.build().unwrap();
            let result = scan
                .to_arrow_checked_inline(metadata.as_ref(), physical.clone())
                .unwrap();
            let mut future = std::pin::pin!(result.stream().try_collect::<Vec<_>>());
            let batches = match future
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
            {
                Poll::Ready(value) => value.unwrap(),
                Poll::Pending => panic!("checked inline execution tried to await external work"),
            };
            assert_eq!(
                ids(&batches),
                match (v1, filtered) {
                    (false, false) => vec![1, 4],
                    (false, true) => vec![4],
                    (true, false) => vec![1, 2, 3, 4],
                    (true, true) => vec![2, 3, 4],
                }
            );
            assert_eq!(undriven.metrics().num_alive_tasks(), 0);
        }
        let calls = physical.calls.lock().unwrap();
        assert!(calls.iter().any(|(_, role)| *role == DataContentType::Data));
        assert_eq!(
            calls
                .iter()
                .any(|(_, role)| *role == DataContentType::PositionDeletes),
            !v1
        );
        assert_eq!(
            calls
                .iter()
                .any(|(_, role)| *role == DataContentType::EqualityDeletes),
            !v1
        );
        assert_eq!(denied.reads(), 0);
        assert_eq!(denied.denied_reads(), 0, "no raw data/delete fallback");
    }
}

#[path = "checked_positions.rs"]
mod checked_positions;

// This is a trusted public-reader semantics fixture, not native source/P/W or
// decoder qualification. Writer metadata is real; callbacks retain the original
// predecoded array Arcs and the denied FileIO must never be used.
#[test]
fn public_checked_reader_resolves_same_width_fields_by_id_before_fast_paths() {
    use arrow_array::{ArrayRef, Int64Array, RecordBatch, StringArray};
    use arrow_schema::{DataType, Field, Schema as ArrowSchema};
    use iceberg::scan::FileScanTask;
    use iceberg::spec::{DataFileFormat, NestedField, PrimitiveType, Schema, Type};
    use parquet::arrow::ArrowWriter;
    use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
    use std::future::Future;
    use std::task::{Context, Poll, Waker};

    let setup = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let fixture = setup.block_on(build_fixture());
    let undriven = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let denied = crate::frozen_storage::FrozenInventory::new(Default::default());
    let table = Table::builder()
        .metadata(fixture.metadata)
        .identifier(TableIdent::from_strs(["probe", "field_ids"]).unwrap())
        .file_io(denied.file_io())
        .runtime(Runtime::new(&undriven))
        .readonly(true)
        .disable_cache()
        .build()
        .unwrap();
    // Both the name-only and exact-name branches used to confuse old field2
    // with newly projected field3. Equal-ID rename must still retain its data.
    for (physical_name, target_name, target_id) in [
        ("region", "added_s", 3),
        ("added_s", "added_s", 3),
        ("original", "renamed", 2),
    ] {
        let field = |name: &str, data_type: DataType, id: i32| {
            Field::new(name, data_type, true).with_metadata(
                [("PARQUET:field_id".to_owned(), id.to_string())]
                    .into_iter()
                    .collect::<std::collections::HashMap<_, _>>(),
            )
        };
        let physical_schema = Arc::new(ArrowSchema::new(vec![
            field("id", DataType::Int64, 1),
            field(physical_name, DataType::Utf8, 2),
        ]));
        let ids: ArrayRef = Arc::new(Int64Array::from(vec![Some(1), Some(2)]));
        let values: ArrayRef = Arc::new(StringArray::from(vec![Some("old physical value"), None]));
        let physical_batch =
            RecordBatch::try_new(physical_schema.clone(), vec![ids.clone(), values.clone()])
                .unwrap();
        let mut writer = ArrowWriter::try_new(Vec::new(), physical_schema.clone(), None).unwrap();
        writer.write(&physical_batch).unwrap();
        let bytes = bytes::Bytes::from(writer.into_inner().unwrap());
        let actual = ParquetRecordBatchReaderBuilder::try_new(bytes.clone()).unwrap();
        let target_schema = Arc::new(
            Schema::builder()
                .with_schema_id(1)
                .with_fields([
                    Arc::new(NestedField::optional(
                        1,
                        "id",
                        Type::Primitive(PrimitiveType::Long),
                    )),
                    Arc::new(NestedField::optional(
                        target_id,
                        target_name,
                        Type::Primitive(PrimitiveType::String),
                    )),
                ])
                .build()
                .unwrap(),
        );
        let expected = Arc::new(iceberg::arrow::schema_to_arrow_schema(&target_schema).unwrap());
        let physical = Arc::new(TrustedPhysical {
            files: [(
                "data/field-ids".to_owned(),
                TrustedPhysicalFile {
                    extent: bytes.len() as u64,
                    parquet_schema: actual.metadata().file_metadata().schema_descr_ptr(),
                    arrow_schema: physical_schema,
                    batches: vec![(physical_batch, 0)],
                },
            )]
            .into_iter()
            .collect(),
            calls: Default::default(),
            expected: expected.clone(),
            owner: Arc::new(()),
        });
        let tasks = vec![
            FileScanTask::builder()
                .with_data_file_path("data/field-ids".to_owned())
                .with_data_file_format(DataFileFormat::Parquet)
                .with_file_size_in_bytes(bytes.len() as u64)
                .with_start(0)
                .with_length(bytes.len() as u64)
                .with_schema(target_schema)
                .with_project_field_ids(vec![1, target_id])
                .with_case_sensitive(true)
                .build()
                .unwrap(),
        ];
        let scan = table.scan().select(["id"]).build().unwrap();
        let result = scan
            .read_planned_checked_inline(tasks, physical.clone())
            .unwrap();
        let mut future = std::pin::pin!(result.stream().try_collect::<Vec<_>>());
        let batches = match future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            Poll::Ready(result) => result.unwrap(),
            Poll::Pending => panic!("trusted public checked reader introduced external work"),
        };
        assert_eq!(batches.len(), 1);
        let batch = &batches[0];
        assert_eq!(batch.num_rows(), 2);
        assert_eq!(batch.schema(), expected);
        assert_eq!(batch.schema().field(1).name(), target_name);
        assert!(Arc::ptr_eq(batch.column(0), &ids));
        if target_id == 3 {
            assert_eq!(
                batch.column(1).null_count(),
                2,
                "old field2 is not new field3"
            );
        } else {
            assert!(Arc::ptr_eq(batch.column(1), &values));
            assert_eq!(batch.column(1).null_count(), 1);
        }
        assert_eq!(
            physical.calls.lock().unwrap().as_slice(),
            &[(
                "data/field-ids".to_owned(),
                iceberg::spec::DataContentType::Data,
            )]
        );
        assert_eq!(undriven.metrics().num_alive_tasks(), 0);
        assert_eq!(denied.reads(), 0);
        assert_eq!(denied.denied_reads(), 0, "no raw FileIO fallback");
    }
}
