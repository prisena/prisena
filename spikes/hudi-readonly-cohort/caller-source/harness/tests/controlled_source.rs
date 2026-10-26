//! Source/reader-injection seam tests, not production budgets or native authority.
use std::fmt;
use std::path::Path as FsPath;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use arrow_array::{BooleanArray, Int32Array, RecordBatch, StringArray};
use async_trait::async_trait;
use datafusion::execution::TaskContext;
use datafusion::physical_plan::collect;
use datafusion::prelude::SessionContext;
use futures::stream::{self, BoxStream};
use hudi_core::config::HudiConfigs;
use hudi_core::config::table::BaseFileFormatValue;
use hudi_core::file_group::base_file::reader::{BaseFileReader, create_default_base_file_reader};
use hudi_core::file_group::reader::FileGroupReader;
use hudi_core::storage::error::{Result as StorageResult, StorageError};
use hudi_core::storage::{BaseFileReaderFactory, Storage};
use hudi_core::table::builder::TableBuilder;
use hudi_core::table::{ReadOptions, Table};
use hudi_datafusion::{ExecutionReaderFactory, HudiDataSource};
use hudi_test::SampleTable;
use object_store::memory::InMemory;
use object_store::path::Path;
use object_store::{
    CopyOptions, Error, GetOptions, GetResult, ListResult, MultipartUpload, ObjectMeta,
    ObjectStore, ObjectStoreExt, PutMultipartOptions, PutOptions, PutPayload, PutResult,
    Result as StoreResult,
};

const BASE: &str = "file:///__caller_only__/table";

#[derive(Debug)]
struct FrozenStore {
    inner: InMemory,
    reads: Mutex<Vec<String>>,
    writes: AtomicUsize,
}
impl fmt::Display for FrozenStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("frozen-caller-store")
    }
}
impl FrozenStore {
    fn deny<T>(&self, operation: &str) -> StoreResult<T> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        Err(Error::NotImplemented {
            operation: operation.into(),
            implementer: "FrozenStore".into(),
        })
    }
    fn observe(&self, path: &Path) {
        assert!(path.as_ref().starts_with("__caller_only__/table"));
        self.reads.lock().unwrap().push(path.to_string());
    }
}
#[async_trait]
impl ObjectStore for FrozenStore {
    async fn put_opts(&self, _: &Path, _: PutPayload, _: PutOptions) -> StoreResult<PutResult> {
        self.deny("put_opts")
    }
    async fn put_multipart_opts(
        &self,
        _: &Path,
        _: PutMultipartOptions,
    ) -> StoreResult<Box<dyn MultipartUpload>> {
        self.deny("put_multipart_opts")
    }
    async fn get_opts(&self, path: &Path, options: GetOptions) -> StoreResult<GetResult> {
        self.observe(path);
        self.inner.get_opts(path, options).await
    }
    fn delete_stream(
        &self,
        _: BoxStream<'static, StoreResult<Path>>,
    ) -> BoxStream<'static, StoreResult<Path>> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        Box::pin(stream::once(async {
            Err(Error::NotImplemented {
                operation: "delete_stream".into(),
                implementer: "FrozenStore".into(),
            })
        }))
    }
    fn list(&self, prefix: Option<&Path>) -> BoxStream<'static, StoreResult<ObjectMeta>> {
        self.observe(prefix.expect("table listing must carry a prefix"));
        self.inner.list(prefix)
    }
    async fn list_with_delimiter(&self, prefix: Option<&Path>) -> StoreResult<ListResult> {
        self.observe(prefix.expect("table listing must carry a prefix"));
        self.inner.list_with_delimiter(prefix).await
    }
    async fn copy_opts(&self, _: &Path, _: &Path, _: CopyOptions) -> StoreResult<()> {
        self.deny("copy_opts")
    }
}

fn regular_files(root: &FsPath, dir: &FsPath, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            regular_files(root, &path, out);
        } else if path.is_file() {
            out.push(path.strip_prefix(root).unwrap().to_path_buf());
        }
    }
}
async fn frozen_fixture(source: &str) -> Arc<FrozenStore> {
    fixture_store(source, false).await
}
async fn fixture_store(source: &str, remove_commit_schema: bool) -> Arc<FrozenStore> {
    let inner = InMemory::new();
    let root = FsPath::new(source);
    let mut files = Vec::new();
    regular_files(root, root, &mut files);
    assert!(!files.is_empty());
    for relative in files {
        let mut bytes = std::fs::read(root.join(&relative)).unwrap();
        if remove_commit_schema
            && relative
                .extension()
                .is_some_and(|extension| extension == "commit")
        {
            let mut metadata: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            metadata["extraMetadata"]
                .as_object_mut()
                .unwrap()
                .remove("schema");
            bytes = serde_json::to_vec(&metadata).unwrap();
        }
        inner
            .put(
                &Path::from(format!(
                    "__caller_only__/table/{}",
                    relative.to_string_lossy()
                )),
                bytes.into(),
            )
            .await
            .unwrap();
    }
    Arc::new(FrozenStore {
        inner,
        reads: Mutex::new(Vec::new()),
        writes: AtomicUsize::new(0),
    })
}

#[derive(Debug)]
struct RecordingBaseFactory {
    calls: AtomicUsize,
    refuse: bool,
}
impl BaseFileReaderFactory for RecordingBaseFactory {
    fn create(
        &self,
        storage: &Arc<Storage>,
        format: &BaseFileFormatValue,
    ) -> StorageResult<Arc<dyn BaseFileReader>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.refuse {
            return Err(StorageError::UnsupportedBaseFileFormat(
                "caller reader refused".into(),
            ));
        }
        // This test deliberately delegates to the stock reader to prove routing.
        // It is not a checked reader or a source-owned budget demonstration.
        create_default_base_file_reader(storage, format)
    }
}
async fn open(source: &str, hook: Arc<RecordingBaseFactory>) -> (Arc<FrozenStore>, Table) {
    let store = frozen_fixture(source).await;
    let storage = Storage::new_with_object_store(
        BASE.parse().unwrap(),
        store.clone(),
        Arc::new(HudiConfigs::empty()),
    )
    .with_base_file_reader_factory(hook);
    assert!(
        storage
            .get_file_data_from_absolute_path("/etc/hudi/conf/hudi-defaults.conf")
            .await
            .is_err()
    );
    let table = TableBuilder::from_storage(storage).build().await.unwrap();
    assert_eq!(table.base_url().as_str().trim_end_matches('/'), BASE);
    (store, table)
}
fn rows(batches: &[RecordBatch]) -> Vec<(i32, String, bool)> {
    batches
        .iter()
        .flat_map(|b| {
            let ids = b.column(0).as_any().downcast_ref::<Int32Array>().unwrap();
            let names = b.column(1).as_any().downcast_ref::<StringArray>().unwrap();
            let active = b.column(2).as_any().downcast_ref::<BooleanArray>().unwrap();
            (0..b.num_rows())
                .map(|i| (ids.value(i), names.value(i).into(), active.value(i)))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[derive(Debug)]
struct ExactTaskFactory {
    expected: Mutex<Option<std::sync::Weak<TaskContext>>>,
    reader: Arc<FileGroupReader>,
    hook: Arc<RecordingBaseFactory>,
    calls: AtomicUsize,
}
impl ExecutionReaderFactory for ExactTaskFactory {
    fn create(
        &self,
        context: Arc<TaskContext>,
        _: &ReadOptions,
    ) -> datafusion::error::Result<Arc<FileGroupReader>> {
        let expected = self
            .expected
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .upgrade()
            .unwrap();
        assert!(
            Arc::ptr_eq(&expected, &context),
            "forward the actual execution Task unchanged"
        );
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(Arc::new(
            self.reader
                .with_base_file_reader_factory(self.hook.clone())
                .map_err(|error| datafusion::error::DataFusionError::External(Box::new(error)))?,
        ))
    }
}

#[tokio::test]
async fn cow_source_propagates_and_exact_task_factory_cannot_be_bypassed() {
    let hook = Arc::new(RecordingBaseFactory {
        calls: AtomicUsize::new(0),
        refuse: false,
    });
    let (store, table) = open(
        &SampleTable::V6Nonpartitioned.path_to_cow_fresh(),
        hook.clone(),
    )
    .await;
    assert!(
        !table
            .get_file_slices(&ReadOptions::new())
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        table
            .create_file_group_reader_with_options(None, [("aws_access_key_id", "override")])
            .await
            .is_err()
    );
    let reader = Arc::new(
        table
            .create_file_group_reader_with_options(None, std::iter::empty::<(&str, &str)>())
            .await
            .unwrap(),
    );
    let factory = Arc::new(ExactTaskFactory {
        expected: Mutex::new(None),
        reader,
        hook: hook.clone(),
        calls: AtomicUsize::new(0),
    });
    let provider = HudiDataSource::from_table(table, [("hoodie.read.input.partitions", "1")])
        .await
        .unwrap()
        .with_execution_reader_factory(factory.clone());
    let context = SessionContext::new();
    context
        .register_table("fixture", Arc::new(provider))
        .unwrap();
    let plan = context
        .sql("SELECT id, name, \"isActive\" FROM fixture WHERE \"byteField\" = 1 ORDER BY id")
        .await
        .unwrap()
        .create_physical_plan()
        .await
        .unwrap();
    let task = context.task_ctx();
    *factory.expected.lock().unwrap() = Some(Arc::downgrade(&task));
    let batches = collect(plan, task).await.unwrap();
    assert_eq!(
        rows(&batches),
        [
            (1, "Alice".into(), false),
            (3, "Carol".into(), true),
            (4, "Diana".into(), true)
        ]
    );
    assert!(factory.calls.load(Ordering::SeqCst) > 0);
    assert!(hook.calls.load(Ordering::SeqCst) > 0);
    let reads = store.reads.lock().unwrap();
    assert!(
        reads
            .iter()
            .any(|p| p.ends_with("/.hoodie/hoodie.properties"))
    );
    assert!(reads.iter().any(|p| p.ends_with(".commit")));
    assert!(reads.iter().any(|p| p.ends_with(".parquet")));
    assert_eq!(store.writes.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn mor_v1_and_v2_keep_caller_source_for_real_parquet_update_blocks() {
    for version in ["1", "2"] {
        let hook = Arc::new(RecordingBaseFactory {
            calls: AtomicUsize::new(0),
            refuse: false,
        });
        let (store, table) = open(
            &SampleTable::V6SimplekeygenNonhivestyle.path_to_mor_parquet_fresh(),
            hook.clone(),
        )
        .await;
        let provider = HudiDataSource::from_table(
            table,
            [
                ("hoodie.read.input.partitions", "1"),
                ("hoodie.read.file.group.reader.version", version),
            ],
        )
        .await
        .unwrap();
        let context = SessionContext::new();
        context
            .register_table("fixture", Arc::new(provider))
            .unwrap();
        let result = context
            .sql("SELECT id, name, \"isActive\" FROM fixture WHERE \"byteField\" = 10 ORDER BY id")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        assert_eq!(
            rows(&result),
            [(1, "Alice".into(), false), (3, "Carol".into(), true)]
        );
        assert!(hook.calls.load(Ordering::SeqCst) > 0);
        assert!(
            store
                .reads
                .lock()
                .unwrap()
                .iter()
                .any(|p| p.contains(".log.")),
            "real logs must be read through the caller store"
        );
        assert_eq!(store.writes.load(Ordering::SeqCst), 0);
    }
}

#[tokio::test]
async fn custom_reader_refusal_never_falls_back_to_stock_cow_parquet_source() {
    let hook = Arc::new(RecordingBaseFactory {
        calls: AtomicUsize::new(0),
        refuse: true,
    });
    let (_store, table) = open(
        &SampleTable::V6Nonpartitioned.path_to_cow_fresh(),
        hook.clone(),
    )
    .await;
    let provider = HudiDataSource::from_table(table, std::iter::empty::<(&str, &str)>())
        .await
        .unwrap();
    let context = SessionContext::new();
    context
        .register_table("fixture", Arc::new(provider))
        .unwrap();
    let frame = context.sql("SELECT id FROM fixture").await.unwrap();
    let result = frame.collect().await;
    assert!(result.is_err());
    assert!(hook.calls.load(Ordering::SeqCst) > 0);
}

#[tokio::test]
async fn caller_source_rejects_storage_options_and_explicit_mutations() {
    let store = frozen_fixture(&SampleTable::V6Nonpartitioned.path_to_cow_fresh()).await;
    let storage = Storage::new_with_object_store(
        BASE.parse().unwrap(),
        store.clone(),
        Arc::new(HudiConfigs::empty()),
    );
    let error = TableBuilder::from_storage(storage)
        .with_storage_option("aws_region", "must-not-resolve")
        .build()
        .await
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("cannot replace a caller-owned source")
    );
    assert!(
        store
            .put(
                &Path::from("__caller_only__/table/forbidden"),
                "write".into()
            )
            .await
            .is_err()
    );
    assert_eq!(store.writes.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn metadata_child_constructor_keeps_the_same_frozen_store() {
    // This duplicates a trusted COW table into the MDT namespace only to test
    // constructor propagation; it is not an HFile/MDT semantic oracle.
    let source = SampleTable::V6Nonpartitioned.path_to_cow_fresh();
    let inner = InMemory::new();
    let root = FsPath::new(&source);
    let mut files = Vec::new();
    regular_files(root, root, &mut files);
    for relative in files {
        let mut bytes = std::fs::read(root.join(&relative)).unwrap();
        if relative == FsPath::new(".hoodie/hoodie.properties") {
            bytes.extend_from_slice(b"\nhoodie.table.metadata.partitions=files\n");
        }
        for prefix in [
            "__caller_only__/table",
            "__caller_only__/table/.hoodie/metadata",
        ] {
            inner
                .put(
                    &Path::from(format!("{prefix}/{}", relative.to_string_lossy())),
                    bytes.clone().into(),
                )
                .await
                .unwrap();
        }
    }
    let store = Arc::new(FrozenStore {
        inner,
        reads: Mutex::new(Vec::new()),
        writes: AtomicUsize::new(0),
    });
    let storage = Storage::new_with_object_store(
        BASE.parse().unwrap(),
        store.clone(),
        Arc::new(HudiConfigs::empty()),
    );
    let table = TableBuilder::from_storage(storage)
        .with_hudi_option("hoodie.table.metadata.partitions", "files")
        .build()
        .await
        .unwrap();
    let child = table.new_metadata_table().await.unwrap();
    assert!(child.is_metadata_table());
    assert!(child.has_caller_owned_source());
    assert!(child.get_timeline().get_latest_commit_timestamp().is_ok());
    assert!(
        store
            .reads
            .lock()
            .unwrap()
            .iter()
            .any(|path| path.ends_with("/.hoodie/metadata/.hoodie/hoodie.properties"))
    );
    assert_eq!(store.writes.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn missing_commit_schema_cannot_bypass_refusing_base_reader_hook() {
    // Synthetic absence variant of the exact fixture; this is a routing
    // regression, not another official semantic oracle.
    let store = fixture_store(&SampleTable::V6Nonpartitioned.path_to_cow_fresh(), true).await;
    let hook = Arc::new(RecordingBaseFactory {
        calls: AtomicUsize::new(0),
        refuse: true,
    });
    let storage = Storage::new_with_object_store(
        BASE.parse().unwrap(),
        store.clone(),
        Arc::new(HudiConfigs::empty()),
    )
    .with_base_file_reader_factory(hook.clone());
    let table = TableBuilder::from_storage(storage).build().await.unwrap();
    let error = table.get_schema().await.unwrap_err();
    assert!(error.to_string().contains("caller reader refused"));
    assert!(hook.calls.load(Ordering::SeqCst) > 0);
    assert!(
        !store
            .reads
            .lock()
            .unwrap()
            .iter()
            .any(|path| path.ends_with(".parquet")),
        "refusal precedes any base-file I/O"
    );
    assert_eq!(store.writes.load(Ordering::SeqCst), 0);
}

async fn real_mdt_fixture_table(
    refuse: bool,
) -> (Arc<FrozenStore>, Table, Arc<RecordingBaseFactory>) {
    // Fresh official table, including its real .hoodie/metadata HFiles/logs.
    let archive = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../upstream/crates/test/data/quickstart_trips_table/mor/avro/v8_trips_8i3u1d.zip");
    let extracted = hudi_test::extract_test_table_fresh(&archive);
    let source = extracted.join("v8_trips_8i3u1d");
    let hook = Arc::new(RecordingBaseFactory {
        calls: AtomicUsize::new(0),
        refuse,
    });
    let (store, table) = open(source.to_str().unwrap(), hook.clone()).await;
    (store, table, hook)
}

#[tokio::test]
async fn real_mdt_files_partition_reads_only_the_caller_held_store() {
    let (store, table, hook) = real_mdt_fixture_table(false).await;
    let batch = table
        .read_metadata_table_files_partition_arrow(&[])
        .await
        .unwrap();
    assert!(
        batch.num_rows() > 0,
        "the actual files partition must produce records"
    );
    assert!(batch.column_by_name("key").is_some());
    assert!(batch.column_by_name("filesystemMetadata").is_some());
    assert!(
        hook.calls.load(Ordering::SeqCst) > 0,
        "real MDT base reads retain the factory"
    );
    let reads = store.reads.lock().unwrap();
    assert!(
        reads
            .iter()
            .any(|path| path.contains("/.hoodie/metadata/files/") && path.ends_with(".hfile")),
        "actual MDT HFile I/O must reach the caller store"
    );
    assert_eq!(store.writes.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn real_mdt_files_partition_cannot_discard_a_refusing_reader_hook() {
    let (store, table, hook) = real_mdt_fixture_table(true).await;
    let error = table
        .read_metadata_table_files_partition_arrow(&[])
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("caller reader refused"),
        "MDT must return the caller hook refusal: {error}"
    );
    assert!(hook.calls.load(Ordering::SeqCst) > 0);
    assert!(
        !store
            .reads
            .lock()
            .unwrap()
            .iter()
            .any(|path| path.contains("/.hoodie/metadata/files/") && path.ends_with(".hfile")),
        "a refused base reader must not read an MDT HFile through another backend"
    );
    assert_eq!(store.writes.load(Ordering::SeqCst), 0);
}
