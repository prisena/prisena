//! Public-reader differential semantics. These trusted predecoded fixtures do
//! not claim physical decoding, native source authority, original P/W funding,
//! or alias qualification. Both modes enter the same official public inline
//! reader and original positional parser; only membership storage is selected.
use super::*;
use arrow_array::{BooleanArray, Int64Array, RecordBatch, StringArray};
use iceberg::arrow::{
    CheckedParquetFile, CheckedParquetReader, CheckedPositionControl, CheckedPositionRequest,
    CheckedPositions, CheckedProcessingControl, CheckedReadRefusal, CheckedReaderLayouts,
    CheckedWorkOwner, ScanMetrics,
};
use iceberg::scan::{FileScanTask, FileScanTaskDeleteFile};
use iceberg::spec::{DataContentType, DataFileFormat};
use std::alloc::Layout;
use std::sync::Mutex;

#[derive(Debug, Default)]
struct FixtureControl {
    selected: Mutex<Vec<Vec<u64>>>,
}
impl CheckedProcessingControl for FixtureControl {
    fn before_reader(&self, _: CheckedReaderLayouts) -> iceberg::Result<CheckedWorkOwner> {
        Ok(Arc::new(()))
    }
    fn before_stream(
        &self,
        _: &CheckedWorkOwner,
        _: Layout,
        _: Layout,
    ) -> iceberg::Result<CheckedWorkOwner> {
        Ok(Arc::new(()))
    }
    fn before_task(
        &self,
        _: &FileScanTask,
        _: &CheckedParquetFile,
    ) -> iceberg::Result<CheckedWorkOwner> {
        Ok(Arc::new(()))
    }
    fn retain_equality(
        &self,
        owner: &CheckedWorkOwner,
        compilation: Arc<iceberg::arrow::CheckedEqualityCompilation>,
    ) -> iceberg::Result<CheckedWorkOwner> {
        // Explicit caller-paid source fixture only, never NativeReader authority.
        Ok(Arc::new((owner.clone(), compilation)))
    }
    fn before_batch(
        &self,
        _: &CheckedWorkOwner,
        _: &RecordBatch,
        _: u64,
    ) -> iceberg::Result<CheckedWorkOwner> {
        Ok(Arc::new(()))
    }
    fn after_batch(&self, batch: RecordBatch, _: CheckedWorkOwner) -> iceberg::Result<RecordBatch> {
        Ok(batch)
    }
    fn own_error(&self, cause: iceberg::Error, _: CheckedWorkOwner) -> iceberg::Error {
        cause
    }
}
impl CheckedPositionControl for FixtureControl {
    fn before_positions(
        &self,
        request: CheckedPositionRequest<'_>,
    ) -> iceberg::Result<CheckedWorkOwner> {
        assert!(request.storage_bytes().is_some());
        Ok(Arc::new(()))
    }
    fn before_position_batch(&self, _: &RecordBatch) -> iceberg::Result<CheckedWorkOwner> {
        Ok(Arc::new(()))
    }
    fn filter_positions(
        &self,
        batch: RecordBatch,
        first: u64,
        positions: Arc<CheckedPositions>,
        _: CheckedWorkOwner,
    ) -> iceberg::Result<RecordBatch> {
        self.selected
            .lock()
            .unwrap()
            .push(positions.values().to_vec());
        let end = first.checked_add(batch.num_rows() as u64).unwrap();
        let selected = BooleanArray::from_iter((first..end).map(|row| !positions.contains(row)));
        datafusion::arrow::compute::filter_record_batch(&batch, &selected).map_err(Into::into)
    }
    fn own_position_error(&self, cause: iceberg::Error, _: CheckedWorkOwner) -> iceberg::Error {
        cause
    }
    fn position_refusal(&self) -> iceberg::Error {
        iceberg::Error::new(
            iceberg::ErrorKind::PreconditionFailed,
            "trusted position fixture refused",
        )
    }
}
#[derive(Debug)]
struct PositionReader {
    inner: TrustedPhysical,
    sorted: Option<Arc<FixtureControl>>,
}
impl CheckedParquetReader for PositionReader {
    fn open(
        &self,
        path: &str,
        extent: u64,
        role: DataContentType,
        key: Option<&[u8]>,
        metrics: &ScanMetrics,
    ) -> iceberg::Result<CheckedParquetFile> {
        self.inner.open(path, extent, role, key, metrics)
    }
    fn expected_schema(&self) -> &arrow_schema::SchemaRef {
        self.inner.expected_schema()
    }
    fn refusal(&self, reason: CheckedReadRefusal) -> iceberg::Error {
        self.inner.refusal(reason)
    }
    fn processing_control(&self) -> Option<Arc<dyn CheckedProcessingControl>> {
        self.sorted
            .clone()
            .map(|c| c as Arc<dyn CheckedProcessingControl>)
    }
    fn position_control(&self) -> Option<Arc<dyn CheckedPositionControl>> {
        self.sorted
            .clone()
            .map(|c| c as Arc<dyn CheckedPositionControl>)
    }
}
fn position_batch(paths: Vec<Option<&str>>, positions: Vec<Option<i64>>) -> RecordBatch {
    let schema = Arc::new(arrow_schema::Schema::new(vec![
        arrow_schema::Field::new("file_path", arrow_schema::DataType::Utf8, true),
        arrow_schema::Field::new("pos", arrow_schema::DataType::Int64, true),
    ]));
    RecordBatch::try_new(
        schema,
        vec![
            Arc::new(StringArray::from(paths)),
            Arc::new(Int64Array::from(positions)),
        ],
    )
    .unwrap()
}
fn physical(
    inventory: &crate::frozen_storage::FrozenInventory,
    deletes: Vec<RecordBatch>,
    sorted: Option<Arc<FixtureControl>>,
) -> PositionReader {
    let template = TrustedPhysical::from_fixture(inventory);
    let data = template
        .files
        .values()
        .find(|file| {
            file.arrow_schema
                .fields()
                .iter()
                .any(|f| f.name() == "region_before_rename")
        })
        .unwrap();
    let delete = template
        .files
        .values()
        .find(|file| {
            file.arrow_schema
                .fields()
                .first()
                .is_some_and(|f| f.name() == "file_path")
        })
        .unwrap();
    let batch = |values: Vec<i64>| {
        RecordBatch::try_new(
            data.arrow_schema.clone(),
            vec![
                Arc::new(Int64Array::from(values.clone())),
                Arc::new(StringArray::from(vec!["original"; values.len()])),
            ],
        )
        .unwrap()
    };
    let mut files = std::collections::BTreeMap::new();
    files.insert(
        "data/a".to_owned(),
        TrustedPhysicalFile {
            batches: vec![(batch((0..5).collect()), 0), (batch((5..10).collect()), 5)],
            ..data.clone()
        },
    );
    files.insert(
        "data/b".to_owned(),
        TrustedPhysicalFile {
            batches: vec![(batch(vec![100, 101, 102]), i64::MAX as u64 - 1)],
            ..data.clone()
        },
    );
    files.insert(
        "delete/positions".to_owned(),
        TrustedPhysicalFile {
            arrow_schema: deletes.first().unwrap().schema(),
            batches: deletes.into_iter().map(|batch| (batch, 0)).collect(),
            ..delete.clone()
        },
    );
    PositionReader {
        inner: TrustedPhysical {
            files,
            calls: Default::default(),
            expected: template.expected,
            owner: template.owner,
        },
        sorted,
    }
}
fn tasks(table: &Table, reader: &PositionReader) -> Vec<FileScanTask> {
    let delete = FileScanTaskDeleteFile::builder()
        .with_file_path("delete/positions".to_owned())
        .with_file_size_in_bytes(reader.inner.files["delete/positions"].extent)
        .with_file_type(DataContentType::PositionDeletes)
        .with_file_format(DataFileFormat::Parquet)
        .with_partition_spec_id(0)
        .build()
        .unwrap();
    ["data/a", "data/b"]
        .into_iter()
        .map(|path| {
            FileScanTask::builder()
                .with_data_file_path(path.to_owned())
                .with_data_file_format(DataFileFormat::Parquet)
                .with_file_size_in_bytes(reader.inner.files[path].extent)
                .with_start(0)
                .with_length(reader.inner.files[path].extent)
                .with_schema(table.metadata().current_schema().clone())
                .with_project_field_ids(vec![1])
                .with_case_sensitive(true)
                .with_deletes(vec![delete.clone()])
                .build()
                .unwrap()
        })
        .collect()
}
fn read(table: &Table, reader: Arc<PositionReader>) -> iceberg::Result<Vec<RecordBatch>> {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};
    let tasks = tasks(table, &reader);
    let scan = table.scan().select(["id"]).build().unwrap();
    let result = scan.read_planned_checked_inline(tasks, reader)?;
    let mut result = std::pin::pin!(result.stream().try_collect::<Vec<_>>());
    match result
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(result) => result,
        Poll::Pending => panic!("public positional reader introduced external work"),
    }
}
fn table(
    metadata: iceberg::spec::TableMetadata,
    runtime: &tokio::runtime::Runtime,
    denied: &crate::frozen_storage::FrozenInventory,
) -> Table {
    Table::builder()
        .metadata(metadata)
        .identifier(TableIdent::from_strs(["probe", "position-diff"]).unwrap())
        .file_io(denied.file_io())
        .runtime(Runtime::new(runtime))
        .readonly(true)
        .disable_cache()
        .build()
        .unwrap()
}
#[test]
fn public_reader_sorted_positions_match_stock_runs_batches_duplicates_wide_and_physical_ordinals() {
    let setup = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let fixture = setup.block_on(build_fixture());
    let inventory = freeze_fixture(fixture._temp.path());
    let undriven = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let denied = crate::frozen_storage::FrozenInventory::new(Default::default());
    let table = table(fixture.metadata, &undriven, &denied);
    let deletes = vec![
        position_batch(
            vec![
                Some("data/a"),
                Some("data/a"),
                Some("data/b"),
                Some("data/a"),
            ],
            vec![Some(9), Some(9), Some(i64::MAX), Some(2)],
        ),
        position_batch(
            vec![
                Some("data/b"),
                Some("data/a"),
                Some("data/a"),
                Some("unrelated"),
            ],
            vec![Some(0), Some(9), Some(1), Some(3)],
        ),
    ];
    let stock = Arc::new(physical(&inventory, deletes.clone(), None));
    let control = Arc::new(FixtureControl::default());
    let sorted = Arc::new(physical(&inventory, deletes, Some(control.clone())));
    let expected = ids(&read(&table, stock.clone()).unwrap());
    let actual = ids(&read(&table, sorted.clone()).unwrap());
    assert_eq!(expected, vec![0, 3, 4, 5, 6, 7, 8, 100, 102]);
    assert_eq!(actual, expected);
    let seen = control.selected.lock().unwrap();
    assert!(seen.iter().any(|values| values == &[1, 2, 9]));
    assert!(seen.iter().any(|values| values == &[0, i64::MAX as u64]));
    for reader in [stock, sorted] {
        let calls = reader.inner.calls.lock().unwrap();
        assert!(
            calls
                .iter()
                .any(|(_, role)| *role == DataContentType::PositionDeletes)
        );
        assert!(calls.iter().any(|(_, role)| *role == DataContentType::Data));
    }
    assert_eq!(undriven.metrics().num_alive_tasks(), 0);
    assert_eq!((denied.reads(), denied.denied_reads()), (0, 0));
}
#[test]
fn public_reader_sorted_and_stock_preserve_null_negative_and_original_path_diagnostics() {
    let setup = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let fixture = setup.block_on(build_fixture());
    let inventory = freeze_fixture(fixture._temp.path());
    let undriven = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let denied = crate::frozen_storage::FrozenInventory::new(Default::default());
    let table = table(fixture.metadata, &undriven, &denied);
    for (batch, message) in [
        (
            position_batch(vec![None], vec![Some(0)]),
            "null values in delete file",
        ),
        (
            position_batch(vec![Some("data/a")], vec![None]),
            "null values in delete file",
        ),
        (
            position_batch(vec![Some("data/原始-path")], vec![Some(-7)]),
            "negative position in delete file data/原始-path: -7",
        ),
    ] {
        let stock = read(
            &table,
            Arc::new(physical(&inventory, vec![batch.clone()], None)),
        )
        .unwrap_err();
        let sorted = read(
            &table,
            Arc::new(physical(
                &inventory,
                vec![batch],
                Some(Arc::new(FixtureControl::default())),
            )),
        )
        .unwrap_err();
        assert_eq!(sorted.kind(), stock.kind());
        assert_eq!(sorted.message(), stock.message());
        assert_eq!(sorted.message(), message);
    }
    assert_eq!(undriven.metrics().num_alive_tasks(), 0);
    assert_eq!((denied.reads(), denied.denied_reads()), (0, 0));
}

// Trusted predecoded interface differential only. Unlike the actual Host tests,
// these supplied owners are caller fixture storage, not a native P/W grant.
impl iceberg::arrow::CheckedEqualityControl for FixtureControl {
    fn before_file(
        &self,
        _: &CheckedWorkOwner,
        _: &FileScanTaskDeleteFile,
        _: &CheckedParquetFile,
        _: &iceberg::spec::SchemaRef,
        _: Layout,
    ) -> iceberg::Result<CheckedWorkOwner> {
        Ok(Arc::new(()))
    }
    fn before_parse(
        &self,
        _: &CheckedWorkOwner,
        _: &FileScanTaskDeleteFile,
        _: &[RecordBatch],
        _: &iceberg::spec::SchemaRef,
    ) -> iceberg::Result<CheckedWorkOwner> {
        Ok(Arc::new(()))
    }
    fn before_compilation(
        &self,
        _: &CheckedWorkOwner,
        _: Layout,
        _: Layout,
    ) -> iceberg::Result<CheckedWorkOwner> {
        Ok(Arc::new(()))
    }
    fn before_compile(
        &self,
        _: &CheckedWorkOwner,
        _: &iceberg::arrow::CheckedEqualityCompilation,
        _: &FileScanTask,
        _: &CheckedParquetFile,
    ) -> iceberg::Result<CheckedWorkOwner> {
        Ok(Arc::new(()))
    }
    fn own_equality_error(&self, cause: iceberg::Error, _: CheckedWorkOwner) -> iceberg::Error {
        cause
    }
    fn equality_refusal(&self) -> iceberg::Error {
        iceberg::Error::new(
            iceberg::ErrorKind::PreconditionFailed,
            "trusted mixed fixture refused",
        )
    }
}
#[derive(Debug)]
struct MixedReader {
    inner: TrustedPhysical,
    control: Arc<FixtureControl>,
}
impl CheckedParquetReader for MixedReader {
    fn open(
        &self,
        path: &str,
        extent: u64,
        role: DataContentType,
        key: Option<&[u8]>,
        metrics: &ScanMetrics,
    ) -> iceberg::Result<CheckedParquetFile> {
        self.inner.open(path, extent, role, key, metrics)
    }
    fn expected_schema(&self) -> &arrow_schema::SchemaRef {
        self.inner.expected_schema()
    }
    fn refusal(&self, reason: CheckedReadRefusal) -> iceberg::Error {
        self.inner.refusal(reason)
    }
    fn processing_control(&self) -> Option<Arc<dyn CheckedProcessingControl>> {
        Some(self.control.clone())
    }
    fn position_control(&self) -> Option<Arc<dyn CheckedPositionControl>> {
        Some(self.control.clone())
    }
    fn equality_control(&self) -> Option<Arc<dyn iceberg::arrow::CheckedEqualityControl>> {
        Some(self.control.clone())
    }
}
#[test]
fn public_checked_mixed_loader_both_actual_task_orders_keep_positions_physical_and_task_local() {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};
    let setup = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let fixture = setup.block_on(build_fixture());
    let inventory = freeze_fixture(fixture._temp.path());
    let undriven = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let denied = crate::frozen_storage::FrozenInventory::new(Default::default());
    let table = table(fixture.metadata, &undriven, &denied);
    for positions_first in [false, true] {
        let sorted = Arc::new(FixtureControl::default());
        let mut physical = physical(
            &inventory,
            vec![position_batch(
                vec![
                    Some("data/a"),
                    Some("data/a"),
                    Some("data/a"),
                    Some("data/b"),
                ],
                vec![Some(9), Some(1), Some(9), Some(i64::MAX)],
            )],
            Some(sorted.clone()),
        )
        .inner;
        let template = physical.files["data/a"].clone();
        let equality = RecordBatch::try_new(
            template.arrow_schema.clone(),
            vec![
                Arc::new(Int64Array::from(vec![2, 8, 101])),
                Arc::new(StringArray::from(vec!["original"; 3])),
            ],
        )
        .unwrap();
        physical.files.insert(
            "delete/equality".into(),
            TrustedPhysicalFile {
                batches: vec![(equality, 0)],
                ..template
            },
        );
        let reader = Arc::new(MixedReader {
            inner: physical,
            control: sorted.clone(),
        });
        let delete = |path: &str, kind| {
            let builder = FileScanTaskDeleteFile::builder()
                .with_file_path(path.into())
                .with_file_size_in_bytes(reader.inner.files[path].extent)
                .with_file_type(kind)
                .with_file_format(DataFileFormat::Parquet)
                .with_partition_spec_id(0);
            if kind == DataContentType::EqualityDeletes {
                builder.with_equality_ids(Some(vec![1])).build().unwrap()
            } else {
                builder.build().unwrap()
            }
        };
        let position = delete("delete/positions", DataContentType::PositionDeletes);
        let equality = delete("delete/equality", DataContentType::EqualityDeletes);
        let tasks = ["data/a", "data/b"]
            .into_iter()
            .map(|path| {
                FileScanTask::builder()
                    .with_data_file_path(path.into())
                    .with_data_file_format(DataFileFormat::Parquet)
                    .with_file_size_in_bytes(reader.inner.files[path].extent)
                    .with_start(0)
                    .with_length(reader.inner.files[path].extent)
                    .with_schema(table.metadata().current_schema().clone())
                    .with_project_field_ids(vec![1])
                    .with_case_sensitive(true)
                    .with_deletes(if positions_first {
                        vec![position.clone(), equality.clone()]
                    } else {
                        vec![equality.clone(), position.clone()]
                    })
                    .build()
                    .unwrap()
            })
            .collect::<Vec<_>>();
        let scan = table.scan().select(["id"]).build().unwrap();
        let read = scan
            .read_planned_checked_inline(tasks, reader.clone())
            .unwrap();
        let mut future = std::pin::pin!(read.stream().try_collect::<Vec<_>>());
        let batches = match future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            Poll::Ready(result) => result.unwrap(),
            Poll::Pending => panic!("mixed checked producer introduced external work"),
        };
        assert_eq!(ids(&batches), vec![0, 3, 4, 5, 6, 7, 100, 102]);
        let calls = reader.inner.calls.lock().unwrap();
        let actual = calls
            .iter()
            .filter(|(_, kind)| *kind != DataContentType::Data)
            .map(|(_, kind)| *kind)
            .collect::<Vec<_>>();
        let one = if positions_first {
            [
                DataContentType::PositionDeletes,
                DataContentType::EqualityDeletes,
            ]
        } else {
            [
                DataContentType::EqualityDeletes,
                DataContentType::PositionDeletes,
            ]
        };
        assert_eq!(
            actual,
            [one, one].concat(),
            "each Task loads both original families in its supplied order"
        );
        assert_eq!(sorted.selected.lock().unwrap().len(), 3);
    }
    assert_eq!(undriven.metrics().num_alive_tasks(), 0);
    assert_eq!((denied.reads(), denied.denied_reads()), (0, 0));
}
