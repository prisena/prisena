//! Trusted-fixture routing/differential tests. These are not allocation admission,
//! checked-OCF bridge, descriptor authority, cancellation/drain or native tests.
use std::collections::BTreeMap;
use std::error::Error as StdError;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use apache_avro::types::Value;
use apache_avro::{Reader, Schema as AvroSchema};
use arrow_array::Int64Array;
use async_trait::async_trait;
use datafusion::execution::TaskContext;
use datafusion::prelude::SessionContext;
use iceberg::scan::ScanMetadataReader;
use iceberg::spec::{
    Manifest, ManifestFile, ManifestList, ManifestMetadata, SnapshotRef, TableMetadataRef,
    checked_records,
};
use iceberg::{Error, ErrorKind, TableIdent};
use iceberg_datafusion::IcebergStaticTableProvider;
use iceberg_datafusion::read::QueryMetadataReaderFactory;

use super::exact_snapshot_query::{
    CURRENT_SNAPSHOT_ID, SNAPSHOT_ID, build_fixture, build_v1_fixture, cache_disabled_static_table,
    freeze_fixture,
};
use crate::frozen_storage::FrozenInventory;

#[derive(Debug, Clone)]
struct Records {
    writer: AvroSchema,
    values: Vec<Value>,
    metadata: Option<ManifestMetadata>,
}

#[derive(Debug)]
pub(super) struct CheckedCatalog {
    records: BTreeMap<String, Records>,
    list_calls: AtomicUsize,
    manifest_calls: AtomicUsize,
}

impl CheckedCatalog {
    pub(super) fn counts(&self) -> (usize, usize) {
        (
            self.list_calls.load(Ordering::SeqCst),
            self.manifest_calls.load(Ordering::SeqCst),
        )
    }
    /// The *test oracle* parses trusted fixture bytes once, outside execution.
    /// Runtime callbacks below have no bytes, FileIO or Apache Reader available.
    pub(super) fn trusted_fixture(inventory: &FrozenInventory) -> Self {
        let mut records = BTreeMap::new();
        for (path, bytes) in inventory.fixture_entries() {
            if !path.ends_with(".avro") {
                continue;
            }
            let reader = Reader::new(bytes.as_ref()).unwrap();
            let writer = reader.writer_schema().clone();
            let metadata = reader
                .user_metadata()
                .contains_key("schema")
                .then(|| ManifestMetadata::parse(reader.user_metadata()).unwrap());
            checked_records::validate_writer_profile(&writer).unwrap();
            let values = reader.collect::<std::result::Result<Vec<_>, _>>().unwrap();
            records.insert(
                path.clone(),
                Records {
                    writer,
                    values,
                    metadata,
                },
            );
        }
        Self {
            records,
            list_calls: AtomicUsize::new(0),
            manifest_calls: AtomicUsize::new(0),
        }
    }
}

impl iceberg::scan::InlineScanMetadataReader for CheckedCatalog {
    fn check_live(&self) -> iceberg::Result<()> {
        Ok(())
    }

    fn manifest_list_now(
        &self,
        snapshot: &SnapshotRef,
        metadata: &TableMetadataRef,
    ) -> iceberg::Result<Arc<ManifestList>> {
        self.list_calls.fetch_add(1, Ordering::SeqCst);
        let record = self
            .records
            .get(snapshot.manifest_list())
            .ok_or_else(|| Error::new(ErrorKind::DataInvalid, "checked list missing"))?;
        assert!(record.metadata.is_none());
        checked_records::manifest_list(
            &record.writer,
            record.values.clone(),
            metadata.format_version(),
        )
        .map(Arc::new)
    }

    fn manifest_now(&self, parent: &ManifestFile) -> iceberg::Result<Arc<Manifest>> {
        self.manifest_calls.fetch_add(1, Ordering::SeqCst);
        let record = self
            .records
            .get(&parent.manifest_path)
            .ok_or_else(|| Error::new(ErrorKind::DataInvalid, "checked manifest missing"))?;
        checked_records::manifest(
            &record.writer,
            record.metadata.clone().unwrap(),
            record.values.clone(),
            parent,
        )
        .map(Arc::new)
    }
}

#[async_trait]
impl ScanMetadataReader for CheckedCatalog {
    async fn manifest_list(
        &self,
        snapshot: &SnapshotRef,
        metadata: &TableMetadataRef,
    ) -> iceberg::Result<Arc<ManifestList>> {
        iceberg::scan::InlineScanMetadataReader::manifest_list_now(self, snapshot, metadata)
    }
    async fn manifest(&self, parent: &ManifestFile) -> iceberg::Result<Arc<Manifest>> {
        iceberg::scan::InlineScanMetadataReader::manifest_now(self, parent)
    }
}

#[derive(Debug)]
struct Factory {
    reader: Arc<CheckedCatalog>,
    expected_task: Arc<TaskContext>,
    calls: AtomicUsize,
}

impl QueryMetadataReaderFactory for Factory {
    fn for_task(
        &self,
        task: &Arc<TaskContext>,
    ) -> datafusion::error::Result<Arc<dyn ScanMetadataReader>> {
        // This trusted test binds the actual Arc, beyond just shared resources.
        // Native funding/source authority is a separate later acceptance gate.
        if !Arc::ptr_eq(task, &self.expected_task) {
            return Err(datafusion::error::DataFusionError::Execution(
                "different executing task".to_owned(),
            ));
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.reader.clone())
    }
}

async fn collect_query(
    context: &SessionContext,
    sql: &str,
    task: Arc<TaskContext>,
) -> datafusion::error::Result<Vec<arrow_array::RecordBatch>> {
    let plan = context.sql(sql).await?.create_physical_plan().await?;
    datafusion::physical_plan::collect(plan, task).await
}

#[tokio::test]
async fn actual_provider_checked_v1_v2_repeated_scans_keep_deletes_rename_and_no_raw_metadata_io() {
    for v1 in [true, false] {
        let fixture = if v1 {
            build_v1_fixture().await
        } else {
            build_fixture().await
        };
        let inventory = freeze_fixture(fixture._temp.path());
        let reader = Arc::new(CheckedCatalog::trusted_fixture(&inventory));
        let data_only = inventory.data_only();
        let table = cache_disabled_static_table(
            fixture.metadata,
            TableIdent::from_strs(["prisena", "checked_source"]).unwrap(),
            data_only.file_io(),
        );
        let context = SessionContext::new();
        let task = context.task_ctx();
        let factory = Arc::new(Factory {
            reader: reader.clone(),
            expected_task: task.clone(),
            calls: AtomicUsize::new(0),
        });
        let provider = IcebergStaticTableProvider::try_new_from_table_snapshot(table, SNAPSHOT_ID)
            .await
            .unwrap()
            .with_metadata_reader_factory(factory.clone());
        context.register_table("data", Arc::new(provider)).unwrap();
        for _ in 0..2 {
            let batches = collect_query(&context, "SELECT id FROM data ORDER BY id", task.clone())
                .await
                .unwrap();
            let ids = batches
                .iter()
                .flat_map(|batch| {
                    batch
                        .column(0)
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap()
                        .values()
                        .to_vec()
                })
                .collect::<Vec<_>>();
            assert_eq!(ids, if v1 { vec![1, 2, 3, 4] } else { vec![1, 4] });
        }
        assert_eq!(factory.calls.load(Ordering::SeqCst), 2);
        assert_eq!(reader.list_calls.load(Ordering::SeqCst), 2);
        assert!(reader.manifest_calls.load(Ordering::SeqCst) >= 2);
        assert_eq!(
            data_only.denied_reads(),
            0,
            "metadata route must never ask stock FileIO"
        );
        assert!(
            data_only.reads() > 0,
            "data and delete oracle still reads physical files"
        );
        assert_eq!(data_only.denied_mutations(), 0);
    }
}

#[tokio::test]
async fn injected_missing_list_and_missing_manifest_refuse_without_cache_or_fileio_fallback() {
    for missing_list in [true, false] {
        let fixture = build_fixture().await;
        let inventory = freeze_fixture(fixture._temp.path());
        let mut reader = CheckedCatalog::trusted_fixture(&inventory);
        reader
            .records
            .retain(|_, record| record.metadata.is_some() == missing_list);
        let reader = Arc::new(reader);
        let data_only = inventory.data_only();
        let table = cache_disabled_static_table(
            fixture.metadata,
            TableIdent::from_strs(["prisena", "missing_checked_source"]).unwrap(),
            data_only.file_io(),
        );
        let context = SessionContext::new();
        let task = context.task_ctx();
        let factory = Arc::new(Factory {
            reader: reader.clone(),
            expected_task: task.clone(),
            calls: AtomicUsize::new(0),
        });
        let provider = IcebergStaticTableProvider::try_new_from_table_snapshot(table, SNAPSHOT_ID)
            .await
            .unwrap()
            .with_metadata_reader_factory(factory);
        context.register_table("data", Arc::new(provider)).unwrap();
        let error = collect_query(&context, "SELECT id FROM data", task)
            .await
            .unwrap_err();
        assert!(error.to_string().contains(if missing_list {
            "checked list missing"
        } else {
            "checked manifest missing"
        }));
        assert_eq!(reader.list_calls.load(Ordering::SeqCst), 1);
        assert_eq!(data_only.denied_reads(), 0);
    }
}

#[derive(Debug)]
struct OriginalFailure {
    drops: Arc<AtomicUsize>,
}
impl fmt::Display for OriginalFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("original typed checked-source failure")
    }
}
impl StdError for OriginalFailure {}
impl Drop for OriginalFailure {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Debug)]
struct FailingReader {
    drops: Arc<AtomicUsize>,
}
#[async_trait]
impl ScanMetadataReader for FailingReader {
    async fn manifest_list(
        &self,
        _: &SnapshotRef,
        _: &TableMetadataRef,
    ) -> iceberg::Result<Arc<ManifestList>> {
        Err(
            Error::new(ErrorKind::DataInvalid, "checked source refused").with_source(
                OriginalFailure {
                    drops: self.drops.clone(),
                },
            ),
        )
    }
    async fn manifest(&self, _: &ManifestFile) -> iceberg::Result<Arc<Manifest>> {
        panic!("list failure must stop before manifest")
    }
}
#[derive(Debug)]
struct FailingFactory {
    reader: Arc<FailingReader>,
}
impl QueryMetadataReaderFactory for FailingFactory {
    fn for_task(
        &self,
        _: &Arc<TaskContext>,
    ) -> datafusion::error::Result<Arc<dyn ScanMetadataReader>> {
        Ok(self.reader.clone())
    }
}

#[tokio::test]
async fn actual_provider_keeps_original_typed_failure_owned_until_error_drop() {
    let fixture = build_fixture().await;
    let inventory = freeze_fixture(fixture._temp.path()).data_only();
    let table = cache_disabled_static_table(
        fixture.metadata,
        TableIdent::from_strs(["prisena", "owning_failure"]).unwrap(),
        inventory.file_io(),
    );
    let drops = Arc::new(AtomicUsize::new(0));
    let provider = IcebergStaticTableProvider::try_new_from_table_snapshot(table, SNAPSHOT_ID)
        .await
        .unwrap()
        .with_metadata_reader_factory(Arc::new(FailingFactory {
            reader: Arc::new(FailingReader {
                drops: drops.clone(),
            }),
        }));
    let context = SessionContext::new();
    context.register_table("data", Arc::new(provider)).unwrap();
    let error = collect_query(&context, "SELECT id FROM data", context.task_ctx())
        .await
        .unwrap_err();
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    let mut cause: &(dyn StdError + 'static) = &error;
    let mut found = false;
    loop {
        found |= cause.downcast_ref::<OriginalFailure>().is_some();
        let Some(next) = cause.source() else {
            break;
        };
        cause = next;
    }
    assert!(
        found,
        "original typed failure must not be stringified: {error:?}"
    );
    drop(error);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(inventory.denied_reads(), 0);
}

#[tokio::test]
async fn actual_provider_refuses_wrong_executing_task_before_metadata_and_preserves_empty_snapshot()
{
    let fixture = build_fixture().await;
    let inventory = freeze_fixture(fixture._temp.path());
    let reader = Arc::new(CheckedCatalog::trusted_fixture(&inventory));
    let table = cache_disabled_static_table(
        fixture.metadata,
        TableIdent::from_strs(["prisena", "wrong_task"]).unwrap(),
        inventory.data_only().file_io(),
    );
    let context = SessionContext::new();
    let factory = Arc::new(Factory {
        reader: reader.clone(),
        expected_task: context.task_ctx(),
        calls: AtomicUsize::new(0),
    });
    let provider =
        IcebergStaticTableProvider::try_new_from_table_snapshot(table.clone(), SNAPSHOT_ID)
            .await
            .unwrap()
            .with_metadata_reader_factory(factory.clone());
    context.register_table("data", Arc::new(provider)).unwrap();
    let error = collect_query(
        &context,
        "SELECT id FROM data",
        SessionContext::new().task_ctx(),
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("different executing task"));
    assert_eq!(reader.list_calls.load(Ordering::SeqCst), 0);
    let empty = IcebergStaticTableProvider::try_new_from_table_snapshot(table, CURRENT_SNAPSHOT_ID)
        .await
        .unwrap()
        .with_metadata_reader_factory(factory.clone());
    context.register_table("empty", Arc::new(empty)).unwrap();
    let batches = collect_query(
        &context,
        "SELECT id FROM empty",
        factory.expected_task.clone(),
    )
    .await
    .unwrap();
    assert_eq!(
        batches.iter().map(|batch| batch.num_rows()).sum::<usize>(),
        0
    );
}

#[tokio::test]
async fn checked_provider_partition_evolution_and_filtered_renamed_projection_keep_literal_results()
{
    let fixture = super::exact_snapshot_query::build_partition_evolution_fixture().await;
    let inventory = freeze_fixture(fixture._temp.path());
    let reader = Arc::new(CheckedCatalog::trusted_fixture(&inventory));
    let data_only = inventory.data_only();
    let table = cache_disabled_static_table(
        fixture.metadata,
        TableIdent::from_strs(["prisena", "checked_partition_evolution"]).unwrap(),
        data_only.file_io(),
    );
    let context = SessionContext::new();
    let task = context.task_ctx();
    let factory = Arc::new(Factory {
        reader,
        expected_task: task.clone(),
        calls: AtomicUsize::new(0),
    });
    let provider = IcebergStaticTableProvider::try_new_from_table_snapshot(table, SNAPSHOT_ID)
        .await
        .unwrap()
        .with_metadata_reader_factory(factory);
    context.register_table("data", Arc::new(provider)).unwrap();
    let batches = collect_query(
        &context,
        "SELECT id FROM data WHERE region = 'east' ORDER BY id",
        task,
    )
    .await
    .unwrap();
    let ids = batches
        .iter()
        .flat_map(|batch| {
            batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .values()
                .to_vec()
        })
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![11]);
    assert_eq!(data_only.denied_reads(), 0);
}

#[tokio::test]
async fn checked_reader_failure_cannot_borrow_a_previously_warmed_raw_metadata_cache() {
    let fixture = build_fixture().await;
    let inventory = freeze_fixture(fixture._temp.path());
    let table = iceberg::table::Table::builder()
        .metadata(fixture.metadata)
        .identifier(TableIdent::from_strs(["prisena", "warmed_cache"]).unwrap())
        .file_io(inventory.file_io())
        .runtime(iceberg::Runtime::try_current().unwrap())
        .readonly(true)
        .build()
        .unwrap();
    let legacy =
        IcebergStaticTableProvider::try_new_from_table_snapshot(table.clone(), SNAPSHOT_ID)
            .await
            .unwrap();
    let context = SessionContext::new();
    context.register_table("legacy", Arc::new(legacy)).unwrap();
    collect_query(&context, "SELECT id FROM legacy", context.task_ctx())
        .await
        .unwrap();
    let mut checked = CheckedCatalog::trusted_fixture(&inventory);
    checked
        .records
        .retain(|_, record| record.metadata.is_none());
    let checked = Arc::new(checked);
    let task = context.task_ctx();
    let factory = Arc::new(Factory {
        reader: checked.clone(),
        expected_task: task.clone(),
        calls: AtomicUsize::new(0),
    });
    let provider = IcebergStaticTableProvider::try_new_from_table_snapshot(table, SNAPSHOT_ID)
        .await
        .unwrap()
        .with_metadata_reader_factory(factory);
    context
        .register_table("checked", Arc::new(provider))
        .unwrap();
    let reads_before = inventory.reads();
    let error = collect_query(&context, "SELECT id FROM checked", task)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("checked manifest missing"));
    assert_eq!(checked.list_calls.load(Ordering::SeqCst), 1);
    assert!(checked.manifest_calls.load(Ordering::SeqCst) > 0);
    assert_eq!(
        inventory.reads(),
        reads_before,
        "must not re-open raw metadata or execute data after metadata refusal"
    );
}
