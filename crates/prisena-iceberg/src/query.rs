use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{Display, Formatter};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bytes::Bytes;
use datafusion::catalog::TableProvider;
use futures::TryStreamExt;
use futures::stream::BoxStream;
use iceberg::TableIdent;
use iceberg::io::{
    FileIOBuilder, FileMetadata, FileRead, FileWrite, InputFile, OutputFile, Storage,
    StorageConfig, StorageFactory,
};
use iceberg::spec::TableMetadata;
use iceberg::table::Table;
use iceberg::{Error, ErrorKind};
use iceberg_datafusion::IcebergStaticTableProvider;
use serde::{Deserialize, Serialize};

use super::local::IcebergLocalRoot;
use super::remote::{IcebergRemoteArenaSource, IcebergRemoteObject};
use super::{IcebergMemberContent, IcebergQueryAvailability, IcebergTable, reference_to_path};

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergProviderInventory {
    pub manifest_list_paths: u64,
    pub manifest_paths: u64,
    pub active_data_paths: u64,
    pub active_delete_paths: u64,
    pub planned_data_paths: u64,
    pub planned_delete_paths: u64,
    pub planned_delete_associations: u64,
    pub unattached_active_delete_paths: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergQueryAudit {
    pub read_operations: u64,
    pub observed_paths: u64,
    pub observed_bytes: u64,
    pub denied_unadmitted_reads: u64,
    pub denied_mutations: u64,
}

#[derive(Debug)]
pub enum IcebergQueryError {
    Unavailable { code: String, reason: String },
    RetainedMetadata(String),
    SourceRevision { path: String, reason: String },
    Inventory(String),
    Provider(String),
    Audit(String),
}

impl Display for IcebergQueryError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable { code, reason } => {
                write!(formatter, "Iceberg Query is unavailable ({code}): {reason}")
            }
            Self::RetainedMetadata(reason) => {
                write!(formatter, "retained Iceberg metadata is invalid: {reason}")
            }
            Self::SourceRevision { path, reason } => {
                write!(
                    formatter,
                    "Iceberg source revision changed at {path}: {reason}"
                )
            }
            Self::Inventory(reason) => {
                write!(formatter, "Iceberg provider inventory disagrees: {reason}")
            }
            Self::Provider(reason) => {
                write!(formatter, "Iceberg provider rejected Query: {reason}")
            }
            Self::Audit(reason) => write!(formatter, "Iceberg Query read audit failed: {reason}"),
        }
    }
}

impl std::error::Error for IcebergQueryError {}

pub struct IcebergQueryProvider {
    provider: Arc<dyn TableProvider>,
    storage: QueryStorageState,
    inventory: IcebergProviderInventory,
}

enum QueryStorageState {
    Local(Arc<FrozenStorageState>),
    Remote(Arc<FrozenRemoteStorageState>),
}

impl IcebergQueryProvider {
    pub fn table_provider(&self) -> Arc<dyn TableProvider> {
        Arc::clone(&self.provider)
    }

    pub fn inventory(&self) -> &IcebergProviderInventory {
        &self.inventory
    }

    pub async fn validate_after_query(&self) -> Result<IcebergQueryAudit, IcebergQueryError> {
        let (read_operations, observed_paths, observed_bytes, denied_reads, denied_mutations) =
            match &self.storage {
                QueryStorageState::Local(storage) => {
                    validate_source_revisions(Arc::clone(storage)).await?;
                    (
                        storage.audit.read_operations.load(Ordering::Relaxed),
                        storage.audit.read_paths.lock().unwrap().len() as u64,
                        storage.audit.observed_bytes.load(Ordering::Relaxed),
                        storage
                            .audit
                            .denied_unadmitted_reads
                            .load(Ordering::Relaxed),
                        storage.audit.denied_mutations.load(Ordering::Relaxed),
                    )
                }
                QueryStorageState::Remote(storage) => {
                    storage.validate().await?;
                    (
                        storage.audit.read_operations.load(Ordering::Relaxed),
                        storage.audit.read_paths.lock().unwrap().len() as u64,
                        storage.audit.observed_bytes.load(Ordering::Relaxed),
                        storage
                            .audit
                            .denied_unadmitted_reads
                            .load(Ordering::Relaxed),
                        storage.audit.denied_mutations.load(Ordering::Relaxed),
                    )
                }
            };
        if denied_reads != 0 {
            return Err(IcebergQueryError::Audit(format!(
                "{denied_reads} read attempts escaped the frozen inventory"
            )));
        }
        if denied_mutations != 0 {
            return Err(IcebergQueryError::Audit(format!(
                "{denied_mutations} mutation attempts reached the read-only provider"
            )));
        }
        Ok(IcebergQueryAudit {
            read_operations,
            observed_paths,
            observed_bytes,
            denied_unadmitted_reads: denied_reads,
            denied_mutations,
        })
    }

    #[cfg(test)]
    pub(crate) async fn exercise_remote_storage_denials(
        &self,
        unknown_location: &str,
    ) -> Option<(bool, bool)> {
        let QueryStorageState::Remote(state) = &self.storage else {
            return None;
        };
        let storage = FrozenRemoteStorage {
            state: Some(Arc::clone(state)),
        };
        let denied_read = storage.read(unknown_location).await.is_err();
        let denied_write = storage
            .write(unknown_location, Bytes::from_static(b"mutation"))
            .await
            .is_err();
        let denied_writer = storage.writer(unknown_location).await.is_err();
        let denied_delete = storage.delete(unknown_location).await.is_err();
        let denied_delete_prefix = storage.delete_prefix(unknown_location).await.is_err();
        let denied_delete_stream = storage
            .delete_stream(Box::pin(futures::stream::empty()))
            .await
            .is_err();
        let denied_output = storage.new_output(unknown_location).is_err();
        Some((
            denied_read,
            denied_write
                && denied_writer
                && denied_delete
                && denied_delete_prefix
                && denied_delete_stream
                && denied_output,
        ))
    }
}

pub(super) async fn build_query_provider(
    table: &IcebergTable,
) -> Result<IcebergQueryProvider, IcebergQueryError> {
    if let IcebergQueryAvailability::Disabled { code, reason } = table.query_availability() {
        return Err(IcebergQueryError::Unavailable { code, reason });
    }
    if let Some(source) = table.arena.remote_source.as_ref() {
        return build_remote_query_provider(table, Arc::clone(source)).await;
    }

    let metadata_value = table.arena.retained_values.first().ok_or_else(|| {
        IcebergQueryError::RetainedMetadata("metadata value is absent".to_owned())
    })?;
    if metadata_value.summary.media_type != "application/json" {
        return Err(IcebergQueryError::RetainedMetadata(
            "the first retained value is not metadata JSON".to_owned(),
        ));
    }
    let metadata: TableMetadata = serde_json::from_slice(&metadata_value.bytes)
        .map_err(|error| IcebergQueryError::RetainedMetadata(error.to_string()))?;
    let snapshot_id = table
        .arena
        .root
        .bound_snapshot
        .snapshot_id
        .parse::<i64>()
        .map_err(|error| IcebergQueryError::RetainedMetadata(error.to_string()))?;

    let mut entries = BTreeMap::new();
    let manifest_list_value = table.arena.retained_values.get(1).ok_or_else(|| {
        IcebergQueryError::Inventory("retained manifest-list value is absent".to_owned())
    })?;
    insert_entry(
        &mut entries,
        table.arena.manifest_list_path.clone(),
        FrozenEntry::Retained(Arc::clone(&manifest_list_value.bytes)),
    )?;
    for artifact in &table.arena.artifacts {
        let value = table
            .arena
            .retained_values
            .iter()
            .find(|value| value.summary.value_ref == artifact.evidence.retained_value_ref)
            .ok_or_else(|| {
                IcebergQueryError::Inventory(format!(
                    "Manifest {} has no retained value",
                    artifact.evidence.manifest_ref
                ))
            })?;
        insert_entry(
            &mut entries,
            artifact.canonical_path.clone(),
            FrozenEntry::Retained(Arc::clone(&value.bytes)),
        )?;
    }

    let mut active_data = BTreeSet::new();
    let mut active_deletes = BTreeSet::new();
    for subject in table.active_member_subjects() {
        let canonical = subject.member.canonical_path.clone();
        insert_entry(
            &mut entries,
            canonical.clone(),
            FrozenEntry::Live {
                expected_size: subject.file_size_in_bytes,
            },
        )?;
        match subject.member.content {
            IcebergMemberContent::Data => {
                active_data.insert(canonical);
            }
            IcebergMemberContent::PositionDeletes | IcebergMemberContent::EqualityDeletes => {
                active_deletes.insert(canonical);
            }
        }
    }

    let storage = Arc::new(FrozenStorageState {
        root: Some(table.arena.local_root.as_ref().cloned().ok_or_else(|| {
            IcebergQueryError::Inventory("local root descriptor is absent".to_owned())
        })?),
        entries,
        revision_values: BTreeMap::from([(
            table.arena.metadata_path.clone(),
            Arc::clone(&metadata_value.bytes),
        )]),
        audit: FrozenStorageAudit::default(),
    });
    validate_source_revisions(Arc::clone(&storage)).await?;
    let file_io = FileIOBuilder::new(Arc::new(FrozenLocalStorageFactory {
        state: Arc::clone(&storage),
    }))
    .build();
    // The exact upstream revision's metadata-cache key unwraps a v1
    // Snapshot's absent schema-id. Prisena already retains the complete
    // manifest graph, so the static provider deliberately disables that cache
    // through the public Table builder for both v1 and v2.
    let upstream_table = Table::builder()
        .metadata(metadata)
        .identifier(
            TableIdent::from_strs(["prisena", "bound_iceberg"])
                .map_err(|error| IcebergQueryError::Provider(error.to_string()))?,
        )
        .file_io(file_io)
        .runtime(
            iceberg::Runtime::try_current()
                .map_err(|error| IcebergQueryError::Provider(error.to_string()))?,
        )
        .readonly(true)
        .disable_cache()
        .build()
        .map_err(|error| IcebergQueryError::Provider(error.to_string()))?;

    let scan = upstream_table
        .scan()
        .build()
        .map_err(|error| IcebergQueryError::Provider(error.to_string()))?;
    let tasks = scan
        .plan_files()
        .await
        .map_err(|error| IcebergQueryError::Provider(error.to_string()))?
        .try_collect::<Vec<_>>()
        .await
        .map_err(|error| IcebergQueryError::Provider(error.to_string()))?;
    let mut planned_data = BTreeSet::new();
    let mut planned_deletes = BTreeSet::new();
    let mut planned_delete_associations = 0_u64;
    for task in &tasks {
        let data_path = storage.canonical_inventory_path(&task.data_file_path)?;
        if !active_data.contains(&data_path) {
            return Err(IcebergQueryError::Inventory(format!(
                "provider planned unretained data file {}",
                task.data_file_path
            )));
        }
        planned_data.insert(data_path);
        for delete in &task.deletes {
            let delete_path = storage.canonical_inventory_path(&delete.file_path)?;
            if !active_deletes.contains(&delete_path) {
                return Err(IcebergQueryError::Inventory(format!(
                    "provider planned unretained delete file {}",
                    delete.file_path
                )));
            }
            planned_deletes.insert(delete_path);
            planned_delete_associations =
                planned_delete_associations.checked_add(1).ok_or_else(|| {
                    IcebergQueryError::Inventory("delete-association count overflowed".to_owned())
                })?;
        }
    }
    if planned_data != active_data {
        return Err(IcebergQueryError::Inventory(format!(
            "retained active data inventory has {} paths but provider planned {}",
            active_data.len(),
            planned_data.len()
        )));
    }

    let provider =
        IcebergStaticTableProvider::try_new_from_table_snapshot(upstream_table, snapshot_id)
            .await
            .map_err(|error| IcebergQueryError::Provider(error.to_string()))?;
    let inventory = IcebergProviderInventory {
        manifest_list_paths: 1,
        manifest_paths: table.arena.artifacts.len() as u64,
        active_data_paths: active_data.len() as u64,
        active_delete_paths: active_deletes.len() as u64,
        planned_data_paths: planned_data.len() as u64,
        planned_delete_paths: planned_deletes.len() as u64,
        planned_delete_associations,
        unattached_active_delete_paths: active_deletes.len().saturating_sub(planned_deletes.len())
            as u64,
    };
    Ok(IcebergQueryProvider {
        provider: Arc::new(provider),
        storage: QueryStorageState::Local(storage),
        inventory,
    })
}

fn insert_entry(
    entries: &mut BTreeMap<PathBuf, FrozenEntry>,
    path: PathBuf,
    entry: FrozenEntry,
) -> Result<(), IcebergQueryError> {
    if entries.insert(path.clone(), entry).is_some() {
        return Err(IcebergQueryError::Inventory(format!(
            "provider path {} has more than one retained role",
            path.display()
        )));
    }
    Ok(())
}

async fn validate_source_revisions(
    storage: Arc<FrozenStorageState>,
) -> Result<(), IcebergQueryError> {
    tokio::task::spawn_blocking(move || {
        let root = storage
            .root
            .as_ref()
            .ok_or_else(|| IcebergQueryError::SourceRevision {
                path: "<local-root>".to_owned(),
                reason: "local root descriptor is absent".to_owned(),
            })?;
        for (path, expected) in &storage.revision_values {
            let current = root
                .read(path)
                .map_err(|error| IcebergQueryError::SourceRevision {
                    path: path.display().to_string(),
                    reason: error,
                })?;
            if current.as_slice() != expected.as_ref() {
                return Err(IcebergQueryError::SourceRevision {
                    path: path.display().to_string(),
                    reason: "retained metadata bytes no longer match the source".to_owned(),
                });
            }
        }
        for (path, entry) in &storage.entries {
            let metadata =
                root.metadata(path)
                    .map_err(|error| IcebergQueryError::SourceRevision {
                        path: path.display().to_string(),
                        reason: error,
                    })?;
            if !metadata.is_file() {
                return Err(IcebergQueryError::SourceRevision {
                    path: path.display().to_string(),
                    reason: "inventory member is no longer a regular file".to_owned(),
                });
            }
            match entry {
                FrozenEntry::Retained(bytes) => {
                    let current =
                        root.read(path)
                            .map_err(|error| IcebergQueryError::SourceRevision {
                                path: path.display().to_string(),
                                reason: error,
                            })?;
                    if current.as_slice() != bytes.as_ref() {
                        return Err(IcebergQueryError::SourceRevision {
                            path: path.display().to_string(),
                            reason: "retained metadata bytes no longer match the source".to_owned(),
                        });
                    }
                }
                FrozenEntry::Live { expected_size } if metadata.len() != *expected_size => {
                    return Err(IcebergQueryError::SourceRevision {
                        path: path.display().to_string(),
                        reason: format!(
                            "file size changed from {expected_size} to {}",
                            metadata.len()
                        ),
                    });
                }
                FrozenEntry::Live { .. } => {}
            }
        }
        Ok(())
    })
    .await
    .map_err(|error| IcebergQueryError::Provider(error.to_string()))?
}

#[derive(Debug, Default)]
struct FrozenRemoteStorageAudit {
    read_operations: AtomicU64,
    observed_bytes: AtomicU64,
    denied_unadmitted_reads: AtomicU64,
    denied_mutations: AtomicU64,
    read_paths: Mutex<BTreeSet<String>>,
}

#[derive(Debug)]
struct FrozenRemoteStorageState {
    source: Arc<IcebergRemoteArenaSource>,
    entries: BTreeMap<String, FrozenRemoteEntry>,
    audit: FrozenRemoteStorageAudit,
}

#[derive(Clone, Debug)]
enum FrozenRemoteEntry {
    Retained(Arc<[u8]>),
    Live(IcebergRemoteObject),
}

impl FrozenRemoteStorageState {
    async fn validate(&self) -> Result<(), IcebergQueryError> {
        self.source
            .validate()
            .await
            .map_err(|error| IcebergQueryError::SourceRevision {
                path: "remote Iceberg closure".to_owned(),
                reason: error.to_string(),
            })
    }

    fn resolve(&self, location: &str) -> iceberg::Result<(String, FrozenRemoteEntry)> {
        let canonical = match self.source.authorize(location, "Query read") {
            Ok(canonical) => canonical,
            Err(error) => {
                self.audit
                    .denied_unadmitted_reads
                    .fetch_add(1, Ordering::Relaxed);
                return Err(storage_error(error.to_string()));
            }
        };
        let Some(entry) = self.entries.get(&canonical) else {
            self.audit
                .denied_unadmitted_reads
                .fetch_add(1, Ordering::Relaxed);
            return Err(storage_error(format!(
                "Iceberg remote read path {location} is outside the frozen provider inventory"
            )));
        };
        Ok((canonical, entry.clone()))
    }

    fn canonical_inventory_path(&self, location: &str) -> Result<String, IcebergQueryError> {
        self.resolve(location)
            .map(|(location, _)| location)
            .map_err(|error| IcebergQueryError::Inventory(error.to_string()))
    }

    fn record(&self, location: String, bytes: u64) {
        self.audit.read_operations.fetch_add(1, Ordering::Relaxed);
        self.audit
            .observed_bytes
            .fetch_add(bytes, Ordering::Relaxed);
        self.audit.read_paths.lock().unwrap().insert(location);
    }

    fn deny_mutation(&self, operation: &str) -> Error {
        self.audit.denied_mutations.fetch_add(1, Ordering::Relaxed);
        Error::new(
            ErrorKind::FeatureUnsupported,
            format!("Iceberg frozen remote storage denies {operation}"),
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FrozenRemoteStorageFactory {
    #[serde(skip)]
    state: Option<Arc<FrozenRemoteStorageState>>,
}

#[typetag::serde(name = "prisena-iceberg-frozen-remote-factory")]
impl StorageFactory for FrozenRemoteStorageFactory {
    fn build(&self, _config: &StorageConfig) -> iceberg::Result<Arc<dyn Storage>> {
        Ok(Arc::new(FrozenRemoteStorage {
            state: self.state.clone(),
        }))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FrozenRemoteStorage {
    #[serde(skip)]
    state: Option<Arc<FrozenRemoteStorageState>>,
}

impl FrozenRemoteStorage {
    fn state(&self) -> iceberg::Result<&Arc<FrozenRemoteStorageState>> {
        self.state.as_ref().ok_or_else(|| {
            storage_error("deserialized frozen remote storage has no authority".to_owned())
        })
    }
}

#[async_trait]
#[typetag::serde(name = "prisena-iceberg-frozen-remote")]
impl Storage for FrozenRemoteStorage {
    async fn exists(&self, path: &str) -> iceberg::Result<bool> {
        let state = self.state()?;
        state.resolve(path)?;
        Ok(true)
    }

    async fn metadata(&self, path: &str) -> iceberg::Result<FileMetadata> {
        let state = self.state()?;
        let (location, entry) = state.resolve(path)?;
        let size = match &entry {
            FrozenRemoteEntry::Retained(bytes) => bytes.len() as u64,
            FrozenRemoteEntry::Live(object) => {
                state
                    .source
                    .validate_object(object)
                    .await
                    .map_err(|error| storage_error(error.to_string()))?;
                object.size
            }
        };
        state.record(location, 0);
        Ok(FileMetadata { size })
    }

    async fn read(&self, path: &str) -> iceberg::Result<Bytes> {
        let state = self.state()?;
        let (location, entry) = state.resolve(path)?;
        let bytes = read_remote_entry(Arc::clone(state), entry, None).await?;
        state.record(location, bytes.len() as u64);
        Ok(bytes)
    }

    async fn reader(&self, path: &str) -> iceberg::Result<Box<dyn FileRead>> {
        let state = self.state()?;
        let (location, entry) = state.resolve(path)?;
        Ok(Box::new(FrozenRemoteFileReader {
            state: Arc::clone(state),
            location,
            entry,
        }))
    }

    async fn write(&self, _path: &str, _bytes: Bytes) -> iceberg::Result<()> {
        Err(self.state()?.deny_mutation("write"))
    }

    async fn writer(&self, _path: &str) -> iceberg::Result<Box<dyn FileWrite>> {
        Err(self.state()?.deny_mutation("writer"))
    }

    async fn delete(&self, _path: &str) -> iceberg::Result<()> {
        Err(self.state()?.deny_mutation("delete"))
    }

    async fn delete_prefix(&self, _path: &str) -> iceberg::Result<()> {
        Err(self.state()?.deny_mutation("delete_prefix"))
    }

    async fn delete_stream(&self, _paths: BoxStream<'static, String>) -> iceberg::Result<()> {
        Err(self.state()?.deny_mutation("delete_stream"))
    }

    fn new_input(&self, path: &str) -> iceberg::Result<InputFile> {
        self.state()?.resolve(path)?;
        Ok(InputFile::new(Arc::new(self.clone()), path.to_owned()))
    }

    fn new_output(&self, _path: &str) -> iceberg::Result<OutputFile> {
        Err(self.state()?.deny_mutation("new_output"))
    }
}

struct FrozenRemoteFileReader {
    state: Arc<FrozenRemoteStorageState>,
    location: String,
    entry: FrozenRemoteEntry,
}

#[async_trait]
impl FileRead for FrozenRemoteFileReader {
    async fn read(&self, range: Range<u64>) -> iceberg::Result<Bytes> {
        let bytes =
            read_remote_entry(Arc::clone(&self.state), self.entry.clone(), Some(range)).await?;
        self.state.record(self.location.clone(), bytes.len() as u64);
        Ok(bytes)
    }
}

async fn read_remote_entry(
    state: Arc<FrozenRemoteStorageState>,
    entry: FrozenRemoteEntry,
    range: Option<Range<u64>>,
) -> iceberg::Result<Bytes> {
    match entry {
        FrozenRemoteEntry::Retained(bytes) => {
            let range = range.unwrap_or(0..bytes.len() as u64);
            if range.start > range.end {
                return Err(storage_error("Iceberg read range is reversed".to_owned()));
            }
            let start = usize::try_from(range.start)
                .map_err(|_| storage_error("read range start is too large".to_owned()))?;
            let end = usize::try_from(range.end)
                .map_err(|_| storage_error("read range end is too large".to_owned()))?;
            let slice = bytes
                .get(start..end)
                .ok_or_else(|| storage_error("read range exceeds retained bytes".to_owned()))?;
            Ok(Bytes::copy_from_slice(slice))
        }
        FrozenRemoteEntry::Live(object) => {
            let range = range.unwrap_or(0..object.size);
            state
                .source
                .read_range(&object, range)
                .await
                .map_err(|error| storage_error(error.to_string()))
        }
    }
}

pub(super) async fn build_remote_query_provider(
    table: &IcebergTable,
    source: Arc<IcebergRemoteArenaSource>,
) -> Result<IcebergQueryProvider, IcebergQueryError> {
    source
        .validate()
        .await
        .map_err(|error| IcebergQueryError::SourceRevision {
            path: "remote Iceberg closure".to_owned(),
            reason: error.to_string(),
        })?;
    let metadata_value = table.arena.retained_values.first().ok_or_else(|| {
        IcebergQueryError::RetainedMetadata("metadata value is absent".to_owned())
    })?;
    if metadata_value.summary.media_type != "application/json" {
        return Err(IcebergQueryError::RetainedMetadata(
            "the first retained value is not metadata JSON".to_owned(),
        ));
    }
    let metadata: TableMetadata = serde_json::from_slice(&metadata_value.bytes)
        .map_err(|error| IcebergQueryError::RetainedMetadata(error.to_string()))?;
    let snapshot_id = table
        .arena
        .root
        .bound_snapshot
        .snapshot_id
        .parse::<i64>()
        .map_err(|error| IcebergQueryError::RetainedMetadata(error.to_string()))?;

    let mut entries = BTreeMap::new();
    let manifest_list_value = table.arena.retained_values.get(1).ok_or_else(|| {
        IcebergQueryError::Inventory("retained manifest-list value is absent".to_owned())
    })?;
    insert_remote_entry(
        &mut entries,
        source.manifest_list_location.clone(),
        FrozenRemoteEntry::Retained(Arc::clone(&manifest_list_value.bytes)),
    )?;
    for artifact in &table.arena.artifacts {
        let location = artifact.remote_location.clone().ok_or_else(|| {
            IcebergQueryError::Inventory(
                "remote arena contains a Manifest without a remote location".to_owned(),
            )
        })?;
        let value = table
            .arena
            .retained_values
            .iter()
            .find(|value| value.summary.value_ref == artifact.evidence.retained_value_ref)
            .ok_or_else(|| {
                IcebergQueryError::Inventory(format!(
                    "Manifest {} has no retained value",
                    artifact.evidence.manifest_ref
                ))
            })?;
        insert_remote_entry(
            &mut entries,
            location,
            FrozenRemoteEntry::Retained(Arc::clone(&value.bytes)),
        )?;
    }

    let mut active_data = BTreeSet::new();
    let mut active_deletes = BTreeSet::new();
    for subject in table.active_remote_member_subjects() {
        let location = source
            .authorize(&subject.member.location, "retained remote member")
            .map_err(|error| IcebergQueryError::Inventory(error.to_string()))?;
        let object = source.positive_objects.get(&location).ok_or_else(|| {
            IcebergQueryError::Inventory(format!(
                "retained remote member {location} has no positive object revision"
            ))
        })?;
        if object.revision != subject.member.revision || object.size != subject.file_size_in_bytes {
            return Err(IcebergQueryError::Inventory(format!(
                "retained remote member {location} disagrees with its frozen object revision"
            )));
        }
        insert_remote_entry(
            &mut entries,
            location.clone(),
            FrozenRemoteEntry::Live(object.clone()),
        )?;
        match subject.member.content {
            IcebergMemberContent::Data => {
                active_data.insert(location);
            }
            IcebergMemberContent::PositionDeletes | IcebergMemberContent::EqualityDeletes => {
                active_deletes.insert(location);
            }
        }
    }

    let storage = Arc::new(FrozenRemoteStorageState {
        source,
        entries,
        audit: FrozenRemoteStorageAudit::default(),
    });
    storage.validate().await?;
    let file_io = FileIOBuilder::new(Arc::new(FrozenRemoteStorageFactory {
        state: Some(Arc::clone(&storage)),
    }))
    .build();
    let upstream_table = Table::builder()
        .metadata(metadata)
        .identifier(
            TableIdent::from_strs(["prisena", "bound_remote_iceberg"])
                .map_err(|error| IcebergQueryError::Provider(error.to_string()))?,
        )
        .file_io(file_io)
        .runtime(
            iceberg::Runtime::try_current()
                .map_err(|error| IcebergQueryError::Provider(error.to_string()))?,
        )
        .readonly(true)
        .disable_cache()
        .build()
        .map_err(|error| IcebergQueryError::Provider(error.to_string()))?;
    let scan = upstream_table
        .scan()
        .build()
        .map_err(|error| IcebergQueryError::Provider(error.to_string()))?;
    let tasks = scan
        .plan_files()
        .await
        .map_err(|error| IcebergQueryError::Provider(error.to_string()))?
        .try_collect::<Vec<_>>()
        .await
        .map_err(|error| IcebergQueryError::Provider(error.to_string()))?;
    let mut planned_data = BTreeSet::new();
    let mut planned_deletes = BTreeSet::new();
    let mut planned_delete_associations = 0_u64;
    for task in &tasks {
        let data_path = storage.canonical_inventory_path(&task.data_file_path)?;
        if !active_data.contains(&data_path) {
            return Err(IcebergQueryError::Inventory(format!(
                "provider planned unretained remote data file {}",
                task.data_file_path
            )));
        }
        planned_data.insert(data_path);
        for delete in &task.deletes {
            let delete_path = storage.canonical_inventory_path(&delete.file_path)?;
            if !active_deletes.contains(&delete_path) {
                return Err(IcebergQueryError::Inventory(format!(
                    "provider planned unretained remote delete file {}",
                    delete.file_path
                )));
            }
            planned_deletes.insert(delete_path);
            planned_delete_associations =
                planned_delete_associations.checked_add(1).ok_or_else(|| {
                    IcebergQueryError::Inventory(
                        "remote delete-association count overflowed".to_owned(),
                    )
                })?;
        }
    }
    if planned_data != active_data {
        return Err(IcebergQueryError::Inventory(format!(
            "retained remote active data inventory has {} paths but provider planned {}",
            active_data.len(),
            planned_data.len()
        )));
    }
    storage.validate().await?;
    let provider =
        IcebergStaticTableProvider::try_new_from_table_snapshot(upstream_table, snapshot_id)
            .await
            .map_err(|error| IcebergQueryError::Provider(error.to_string()))?;
    let inventory = IcebergProviderInventory {
        manifest_list_paths: 1,
        manifest_paths: table.arena.artifacts.len() as u64,
        active_data_paths: active_data.len() as u64,
        active_delete_paths: active_deletes.len() as u64,
        planned_data_paths: planned_data.len() as u64,
        planned_delete_paths: planned_deletes.len() as u64,
        planned_delete_associations,
        unattached_active_delete_paths: active_deletes.len().saturating_sub(planned_deletes.len())
            as u64,
    };
    Ok(IcebergQueryProvider {
        provider: Arc::new(provider),
        storage: QueryStorageState::Remote(storage),
        inventory,
    })
}

fn insert_remote_entry(
    entries: &mut BTreeMap<String, FrozenRemoteEntry>,
    location: String,
    entry: FrozenRemoteEntry,
) -> Result<(), IcebergQueryError> {
    if entries.insert(location.clone(), entry).is_some() {
        return Err(IcebergQueryError::Inventory(format!(
            "remote provider path {location} has more than one retained role"
        )));
    }
    Ok(())
}

#[derive(Clone, Debug)]
enum FrozenEntry {
    Retained(Arc<[u8]>),
    Live { expected_size: u64 },
}

#[derive(Debug, Default)]
struct FrozenStorageAudit {
    read_operations: AtomicU64,
    observed_bytes: AtomicU64,
    denied_unadmitted_reads: AtomicU64,
    denied_mutations: AtomicU64,
    read_paths: Mutex<BTreeSet<PathBuf>>,
}

#[derive(Debug)]
struct FrozenStorageState {
    root: Option<Arc<IcebergLocalRoot>>,
    entries: BTreeMap<PathBuf, FrozenEntry>,
    revision_values: BTreeMap<PathBuf, Arc<[u8]>>,
    audit: FrozenStorageAudit,
}

impl FrozenStorageState {
    fn resolve(&self, location: &str) -> iceberg::Result<(PathBuf, FrozenEntry)> {
        let requested = reference_to_path(location)
            .map_err(|reason| storage_error(format!("invalid local Iceberg path: {reason}")))?;
        let Some(root) = &self.root else {
            self.audit
                .denied_unadmitted_reads
                .fetch_add(1, Ordering::Relaxed);
            return Err(storage_error(
                "local Iceberg root descriptor is absent".to_owned(),
            ));
        };
        let canonical = root.inventory_path(&requested).map_err(|reason| {
            self.audit
                .denied_unadmitted_reads
                .fetch_add(1, Ordering::Relaxed);
            storage_error(reason)
        })?;
        let Some(entry) = self.entries.get(&canonical) else {
            self.audit
                .denied_unadmitted_reads
                .fetch_add(1, Ordering::Relaxed);
            return Err(storage_error(format!(
                "Iceberg read path {location} is outside the frozen provider inventory"
            )));
        };
        Ok((canonical, entry.clone()))
    }

    fn canonical_inventory_path(&self, location: &str) -> Result<PathBuf, IcebergQueryError> {
        self.resolve(location)
            .map(|(path, _)| path)
            .map_err(|error| IcebergQueryError::Inventory(error.to_string()))
    }

    fn record(&self, path: PathBuf, bytes: u64) {
        self.audit.read_operations.fetch_add(1, Ordering::Relaxed);
        self.audit
            .observed_bytes
            .fetch_add(bytes, Ordering::Relaxed);
        self.audit.read_paths.lock().unwrap().insert(path);
    }

    fn deny_mutation(&self, operation: &str) -> Error {
        self.audit.denied_mutations.fetch_add(1, Ordering::Relaxed);
        Error::new(
            ErrorKind::FeatureUnsupported,
            format!("Iceberg frozen local storage denies {operation}"),
        )
    }
}

fn empty_storage_state() -> Arc<FrozenStorageState> {
    Arc::new(FrozenStorageState {
        root: None,
        entries: BTreeMap::new(),
        revision_values: BTreeMap::new(),
        audit: FrozenStorageAudit::default(),
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FrozenLocalStorageFactory {
    #[serde(skip, default = "empty_storage_state")]
    state: Arc<FrozenStorageState>,
}

#[typetag::serde(name = "prisena-iceberg-frozen-local-factory")]
impl StorageFactory for FrozenLocalStorageFactory {
    fn build(&self, _config: &StorageConfig) -> iceberg::Result<Arc<dyn Storage>> {
        Ok(Arc::new(FrozenLocalStorage {
            state: Arc::clone(&self.state),
        }))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FrozenLocalStorage {
    #[serde(skip, default = "empty_storage_state")]
    state: Arc<FrozenStorageState>,
}

#[async_trait]
#[typetag::serde(name = "prisena-iceberg-frozen-local")]
impl Storage for FrozenLocalStorage {
    async fn exists(&self, path: &str) -> iceberg::Result<bool> {
        self.state.resolve(path)?;
        Ok(true)
    }

    async fn metadata(&self, path: &str) -> iceberg::Result<FileMetadata> {
        let (canonical, entry) = self.state.resolve(path)?;
        let size = match entry {
            FrozenEntry::Retained(bytes) => bytes.len() as u64,
            FrozenEntry::Live { expected_size } => expected_size,
        };
        self.state.record(canonical, 0);
        Ok(FileMetadata { size })
    }

    async fn read(&self, path: &str) -> iceberg::Result<Bytes> {
        let (canonical, entry) = self.state.resolve(path)?;
        let root =
            self.state.root.as_ref().cloned().ok_or_else(|| {
                storage_error("local Iceberg root descriptor is absent".to_owned())
            })?;
        let bytes = read_entry(root, canonical.clone(), entry).await?;
        self.state.record(canonical, bytes.len() as u64);
        Ok(bytes)
    }

    async fn reader(&self, path: &str) -> iceberg::Result<Box<dyn FileRead>> {
        let (canonical, entry) = self.state.resolve(path)?;
        Ok(Box::new(FrozenFileReader {
            state: Arc::clone(&self.state),
            root: self.state.root.as_ref().cloned().ok_or_else(|| {
                storage_error("local Iceberg root descriptor is absent".to_owned())
            })?,
            canonical,
            entry,
        }))
    }

    async fn write(&self, _path: &str, _bytes: Bytes) -> iceberg::Result<()> {
        Err(self.state.deny_mutation("write"))
    }

    async fn writer(&self, _path: &str) -> iceberg::Result<Box<dyn FileWrite>> {
        Err(self.state.deny_mutation("writer"))
    }

    async fn delete(&self, _path: &str) -> iceberg::Result<()> {
        Err(self.state.deny_mutation("delete"))
    }

    async fn delete_prefix(&self, _path: &str) -> iceberg::Result<()> {
        Err(self.state.deny_mutation("delete_prefix"))
    }

    async fn delete_stream(&self, _paths: BoxStream<'static, String>) -> iceberg::Result<()> {
        Err(self.state.deny_mutation("delete_stream"))
    }

    fn new_input(&self, path: &str) -> iceberg::Result<InputFile> {
        self.state.resolve(path)?;
        Ok(InputFile::new(Arc::new(self.clone()), path.to_owned()))
    }

    fn new_output(&self, _path: &str) -> iceberg::Result<OutputFile> {
        Err(self.state.deny_mutation("new_output"))
    }
}

struct FrozenFileReader {
    state: Arc<FrozenStorageState>,
    root: Arc<IcebergLocalRoot>,
    canonical: PathBuf,
    entry: FrozenEntry,
}

#[async_trait]
impl FileRead for FrozenFileReader {
    async fn read(&self, range: Range<u64>) -> iceberg::Result<Bytes> {
        let bytes = read_entry_range(
            Arc::clone(&self.root),
            self.canonical.clone(),
            self.entry.clone(),
            range,
        )
        .await?;
        self.state
            .record(self.canonical.clone(), bytes.len() as u64);
        Ok(bytes)
    }
}

async fn read_entry(
    root: Arc<IcebergLocalRoot>,
    path: PathBuf,
    entry: FrozenEntry,
) -> iceberg::Result<Bytes> {
    match entry {
        FrozenEntry::Retained(bytes) => Ok(Bytes::copy_from_slice(&bytes)),
        FrozenEntry::Live { expected_size } => tokio::task::spawn_blocking(move || {
            let bytes = root.read(&path).map_err(|error| {
                storage_error(format!("could not read {}: {error}", path.display()))
            })?;
            if bytes.len() as u64 != expected_size {
                return Err(storage_error(format!(
                    "Iceberg file {} changed size during Query",
                    path.display()
                )));
            }
            Ok(Bytes::from(bytes))
        })
        .await
        .map_err(|error| storage_error(error.to_string()))?,
    }
}

async fn read_entry_range(
    root: Arc<IcebergLocalRoot>,
    path: PathBuf,
    entry: FrozenEntry,
    range: Range<u64>,
) -> iceberg::Result<Bytes> {
    if range.start > range.end {
        return Err(storage_error("Iceberg read range is reversed".to_owned()));
    }
    match entry {
        FrozenEntry::Retained(bytes) => {
            let start = usize::try_from(range.start)
                .map_err(|_| storage_error("read range start is too large".to_owned()))?;
            let end = usize::try_from(range.end)
                .map_err(|_| storage_error("read range end is too large".to_owned()))?;
            let slice = bytes
                .get(start..end)
                .ok_or_else(|| storage_error("read range exceeds retained bytes".to_owned()))?;
            Ok(Bytes::copy_from_slice(slice))
        }
        FrozenEntry::Live { expected_size } => tokio::task::spawn_blocking(move || {
            if range.end > expected_size {
                return Err(storage_error(format!(
                    "read range exceeds frozen size for {}",
                    path.display()
                )));
            }
            root.read_range_exact(&path, range, expected_size)
                .map(Bytes::from)
                .map_err(storage_error)
        })
        .await
        .map_err(|error| storage_error(error.to_string()))?,
    }
}

fn storage_error(message: String) -> Error {
    Error::new(ErrorKind::DataInvalid, message)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use tempfile::TempDir;

    #[test]
    fn empty_deserialized_storage_fails_closed() {
        let encoded = serde_json::to_string(&FrozenLocalStorageFactory {
            state: empty_storage_state(),
        })
        .expect("serialize factory identity");
        let decoded: FrozenLocalStorageFactory =
            serde_json::from_str(&encoded).expect("deserialize factory identity");
        assert!(decoded.build(&StorageConfig::new()).is_ok());
        assert!(decoded.state.entries.is_empty());
    }

    #[tokio::test]
    async fn frozen_storage_denies_unadmitted_reads_and_every_mutation() {
        let temp = TempDir::new().expect("temporary frozen storage");
        let root = temp.path().canonicalize().expect("canonical root");
        let admitted = root.join("admitted.parquet");
        let unadmitted = root.join("unadmitted.parquet");
        fs::write(&admitted, b"admitted").expect("admitted fixture");
        fs::write(&unadmitted, b"unadmitted").expect("unadmitted fixture");
        let state = Arc::new(FrozenStorageState {
            root: Some(Arc::new(IcebergLocalRoot::open(&root).unwrap())),
            entries: BTreeMap::from([(admitted.clone(), FrozenEntry::Live { expected_size: 8 })]),
            revision_values: BTreeMap::new(),
            audit: FrozenStorageAudit::default(),
        });
        let storage = FrozenLocalStorage {
            state: Arc::clone(&state),
        };

        assert_eq!(
            storage.read(admitted.to_str().unwrap()).await.unwrap(),
            "admitted"
        );
        assert!(storage.read(unadmitted.to_str().unwrap()).await.is_err());
        assert!(
            storage
                .write(admitted.to_str().unwrap(), Bytes::new())
                .await
                .is_err()
        );
        assert_eq!(
            state.audit.denied_unadmitted_reads.load(Ordering::Relaxed),
            1
        );
        assert_eq!(state.audit.denied_mutations.load(Ordering::Relaxed), 1);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn frozen_provider_metadata_and_range_never_follow_a_swapped_outside_symlink() {
        use std::os::unix::fs::symlink;
        use std::sync::atomic::AtomicBool;

        let temp = TempDir::new().expect("temporary frozen storage");
        let root = temp.path().canonicalize().expect("canonical root");
        let victim = root.join("victim");
        let parked = root.join("victim-parked");
        let admitted = victim.join("data.parquet");
        fs::create_dir(&victim).expect("victim directory");
        fs::write(&admitted, b"contained").expect("admitted fixture");
        let outside = TempDir::new().expect("outside fixture");
        fs::write(outside.path().join("data.parquet"), b"outside!!").expect("outside bytes");

        let swapped = Arc::new(AtomicBool::new(false));
        let hook_root = root.clone();
        let hook_outside = outside.path().to_path_buf();
        let hook_swapped = Arc::clone(&swapped);
        let local_root = IcebergLocalRoot::open(&root)
            .unwrap()
            .with_open_hook(Arc::new(move |opened| {
                if opened == hook_root.join("victim") && !hook_swapped.swap(true, Ordering::SeqCst)
                {
                    fs::rename(hook_root.join("victim"), hook_root.join("victim-parked"))
                        .expect("park victim");
                    symlink(&hook_outside, hook_root.join("victim")).expect("swap outside symlink");
                }
            }));
        let state = Arc::new(FrozenStorageState {
            root: Some(Arc::new(local_root)),
            entries: BTreeMap::from([(admitted.clone(), FrozenEntry::Live { expected_size: 9 })]),
            revision_values: BTreeMap::new(),
            audit: FrozenStorageAudit::default(),
        });
        let storage = FrozenLocalStorage {
            state: Arc::clone(&state),
        };

        assert_eq!(
            storage
                .metadata(admitted.to_str().unwrap())
                .await
                .unwrap()
                .size,
            9
        );
        assert!(!swapped.load(Ordering::SeqCst));
        let reader = storage.reader(admitted.to_str().unwrap()).await.unwrap();
        let bytes = reader.read(1..5).await.unwrap();
        assert!(swapped.load(Ordering::SeqCst));
        assert_eq!(bytes.as_ref(), b"onta");
        assert!(storage.read(admitted.to_str().unwrap()).await.is_err());

        fs::remove_file(root.join("victim")).expect("remove swap symlink");
        fs::rename(parked, victim).expect("restore victim");
    }
}
