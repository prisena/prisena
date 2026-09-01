use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{Display, Formatter};
use std::fs::{File, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path as FsPath, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bytes::Bytes;
use futures::StreamExt;
use futures::stream::BoxStream;
use object_store::path::Path;
use object_store::{
    Attributes, CopyOptions, GetOptions, GetResult, GetResultPayload, ListResult, MultipartUpload,
    ObjectMeta, ObjectStore, PutMultipartOptions, PutOptions, PutPayload, PutResult, RenameOptions,
    Result as ObjectStoreResult,
};
use prisena_model::{FileStamp, file_stamp};
use rustix::fs::{Mode, OFlags};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug)]
struct FrozenObject {
    revision: FrozenRevision,
}

#[derive(Clone, Debug)]
pub(crate) enum FrozenRevision {
    ContentSha256 { bytes: u64, sha256: String },
    LocalFileStamp(FileStamp),
}

#[derive(Clone, Debug, Default)]
pub(crate) struct StoreAuditSnapshot {
    pub read_operations: u64,
    pub read_paths: BTreeMap<String, u64>,
    pub observed_read_bytes: u64,
    pub denied_mutations: u64,
    pub denied_unadmitted_reads: u64,
    pub denied_revision_drifts: u64,
}

#[derive(Debug, Default)]
struct StoreAudit {
    read_operations: AtomicU64,
    observed_read_bytes: AtomicU64,
    denied_mutations: AtomicU64,
    denied_unadmitted_reads: AtomicU64,
    denied_revision_drifts: AtomicU64,
    read_paths: Mutex<BTreeMap<String, u64>>,
}

#[derive(Debug)]
struct StoreState {
    root: PathBuf,
    root_descriptor: Arc<File>,
    admitted: Mutex<Option<BTreeMap<String, FrozenObject>>>,
    audit: StoreAudit,
    #[cfg(test)]
    after_directory_open: Option<TestHook>,
}

#[cfg(test)]
#[derive(Clone)]
struct TestHook(Arc<dyn Fn(&FsPath) + Send + Sync>);

#[cfg(test)]
impl std::fmt::Debug for TestHook {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("TestHook(..)")
    }
}

/// Local object-store adapter rooted at one authorized table directory.
///
/// Before publication it permits contained reads needed to build the arena.
/// [`freeze`] replaces that mode exactly once with the complete provider
/// inventory; later reads outside the inventory fail closed. Every mutation is
/// denied in both modes.
#[derive(Clone, Debug)]
pub(crate) struct LocalReadOnlyStore {
    state: Arc<StoreState>,
}

impl LocalReadOnlyStore {
    pub fn new(root: &FsPath) -> Result<Self, String> {
        let canonical_root = root
            .canonicalize()
            .map_err(|error| format!("could not canonicalize Delta table root: {error}"))?;
        if !canonical_root.is_dir() {
            return Err("Delta table root is not a directory".to_owned());
        }
        let root_descriptor = open_absolute_directory_no_follow(&canonical_root)?;
        Ok(Self {
            state: Arc::new(StoreState {
                root: canonical_root.clone(),
                root_descriptor: Arc::new(root_descriptor),
                admitted: Mutex::new(None),
                audit: StoreAudit::default(),
                #[cfg(test)]
                after_directory_open: None,
            }),
        })
    }

    #[cfg(test)]
    fn with_open_hook(mut self, hook: Arc<dyn Fn(&FsPath) + Send + Sync>) -> Self {
        Arc::get_mut(&mut self.state).unwrap().after_directory_open = Some(TestHook(hook));
        self
    }

    pub fn freeze(
        &self,
        objects: impl IntoIterator<Item = (String, FrozenRevision)>,
    ) -> Result<(), String> {
        let mut inventory = BTreeMap::new();
        for (path, revision) in objects {
            let object_path = Path::parse(&path)
                .map_err(|error| format!("invalid provider inventory path {path}: {error}"))?;
            self.authorize_contained(&object_path)
                .map_err(|error| error.to_string())?;
            inventory.insert(object_path.to_string(), FrozenObject { revision });
        }
        let mut admitted = self.state.admitted.lock().unwrap();
        if admitted.is_some() {
            return Err("Delta provider inventory is already frozen".to_owned());
        }
        *admitted = Some(inventory);
        Ok(())
    }

    pub(crate) fn canonical_root(&self) -> &FsPath {
        &self.state.root
    }

    pub(crate) fn require_directory(&self, relative: &str) -> Result<(), String> {
        let path = Path::parse(relative)
            .map_err(|error| format!("invalid Delta directory path {relative}: {error}"))?;
        self.authorize_contained(&path)
            .map_err(|error| error.to_string())?;
        let directory = self
            .open_relative_directory(FsPath::new(path.as_ref()))
            .map_err(|error| error.to_string())?;
        if !directory
            .metadata()
            .map_err(|error| error.to_string())?
            .is_dir()
        {
            return Err(format!("Delta path {relative} is not a directory"));
        }
        Ok(())
    }

    pub(crate) fn inspect_source(&self, path: &str) -> Result<(PathBuf, Metadata), String> {
        let path = Path::parse(path)
            .map_err(|error| format!("invalid Delta source path {path}: {error}"))?;
        self.authorize_contained(&path)
            .map_err(|error| error.to_string())?;
        let file = self
            .open_relative_file(&path)
            .map_err(|error| error.to_string())?;
        let metadata = file.metadata().map_err(|error| error.to_string())?;
        if !metadata.is_file() {
            return Err(format!("Delta source path {path} is not a regular file"));
        }
        Ok((self.state.root.join(path.as_ref()), metadata))
    }

    pub(crate) fn read_source(&self, path: &str) -> Result<(PathBuf, Metadata, Vec<u8>), String> {
        let path = Path::parse(path)
            .map_err(|error| format!("invalid Delta source path {path}: {error}"))?;
        self.authorize_contained(&path)
            .map_err(|error| error.to_string())?;
        let mut file = self
            .open_relative_file(&path)
            .map_err(|error| error.to_string())?;
        let metadata = file.metadata().map_err(|error| error.to_string())?;
        if !metadata.is_file() {
            return Err(format!("Delta source path {path} is not a regular file"));
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        Ok((self.state.root.join(path.as_ref()), metadata, bytes))
    }

    pub(crate) fn list_source(&self, prefix: &str) -> Result<Vec<ObjectMeta>, String> {
        let prefix_path = Path::parse(prefix)
            .map_err(|error| format!("invalid Delta source prefix {prefix}: {error}"))?;
        self.authorize_contained(&prefix_path)
            .map_err(|error| error.to_string())?;
        let mut files = walk_local_files(
            &self.state.root,
            &self.state.root_descriptor,
            FsPath::new(prefix_path.as_ref()),
            #[cfg(test)]
            self.state.after_directory_open.clone(),
        )
        .map_err(|error| error.to_string())?;
        files.sort_by(|left, right| left.relative.cmp(&right.relative));
        files
            .into_iter()
            .map(|listed| {
                let location = Path::parse(listed.relative.to_string_lossy().replace('\\', "/"))
                    .map_err(|error| error.to_string())?;
                object_meta(location, &listed.metadata).map_err(|error| error.to_string())
            })
            .collect()
    }

    pub fn audit(&self) -> StoreAuditSnapshot {
        StoreAuditSnapshot {
            read_operations: self.state.audit.read_operations.load(Ordering::Relaxed),
            read_paths: self.state.audit.read_paths.lock().unwrap().clone(),
            observed_read_bytes: self.state.audit.observed_read_bytes.load(Ordering::Relaxed),
            denied_mutations: self.state.audit.denied_mutations.load(Ordering::Relaxed),
            denied_unadmitted_reads: self
                .state
                .audit
                .denied_unadmitted_reads
                .load(Ordering::Relaxed),
            denied_revision_drifts: self
                .state
                .audit
                .denied_revision_drifts
                .load(Ordering::Relaxed),
        }
    }

    pub fn validate_frozen_inventory(&self) -> Result<(), String> {
        let paths: Vec<_> = self
            .state
            .admitted
            .lock()
            .unwrap()
            .as_ref()
            .ok_or_else(|| "Delta provider inventory is not frozen".to_owned())?
            .keys()
            .cloned()
            .collect();
        for path in paths {
            let path = Path::parse(path).map_err(|error| error.to_string())?;
            let mut file = self
                .open_relative_file(&path)
                .map_err(|error| error.to_string())?;
            let metadata = file.metadata().map_err(|error| error.to_string())?;
            self.validate_frozen_revision(&path, &mut file, &metadata)
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    fn authorize(&self, path: &Path) -> ObjectStoreResult<()> {
        if let Some(admitted) = self.state.admitted.lock().unwrap().as_ref()
            && !admitted.contains_key(path.as_ref())
        {
            self.state
                .audit
                .denied_unadmitted_reads
                .fetch_add(1, Ordering::Relaxed);
            return Err(store_error(format!(
                "read path {} is outside the frozen Delta provider inventory",
                path
            )));
        }
        self.authorize_contained(path)
    }

    fn frozen_contains(&self, path: &Path) -> bool {
        self.state
            .admitted
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|admitted| admitted.contains_key(path.as_ref()))
    }

    fn validate_frozen_revision(
        &self,
        path: &Path,
        file: &mut File,
        metadata: &Metadata,
    ) -> ObjectStoreResult<()> {
        let expected = self
            .state
            .admitted
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|admitted| admitted.get(path.as_ref()).cloned());
        let Some(expected) = expected else {
            return Ok(());
        };
        let agrees = match expected.revision {
            FrozenRevision::ContentSha256 { bytes, sha256 } => {
                file.seek(SeekFrom::Start(0))
                    .map_err(|error| store_error(error.to_string()))?;
                let mut actual = Vec::new();
                file.read_to_end(&mut actual)
                    .map_err(|error| store_error(error.to_string()))?;
                file.seek(SeekFrom::Start(0))
                    .map_err(|error| store_error(error.to_string()))?;
                u64::try_from(actual.len()).unwrap_or(u64::MAX) == bytes
                    && format!("{:x}", Sha256::digest(&actual)) == sha256
            }
            FrozenRevision::LocalFileStamp(expected) => {
                file_stamp(metadata).map_err(store_error)? == expected
            }
        };
        if !agrees {
            self.state
                .audit
                .denied_revision_drifts
                .fetch_add(1, Ordering::Relaxed);
            return Err(store_error(format!(
                "object {} changed after the Delta provider inventory was frozen",
                path
            )));
        }
        Ok(())
    }

    fn authorize_contained(&self, path: &Path) -> ObjectStoreResult<()> {
        let relative = FsPath::new(path.as_ref());
        if relative.as_os_str().is_empty() {
            return Ok(());
        }
        if relative
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
        {
            Ok(())
        } else {
            Err(store_error(format!(
                "read path {} contains a non-normal component",
                path
            )))
        }
    }

    fn open_relative_file(&self, path: &Path) -> std::io::Result<File> {
        let relative = FsPath::new(path.as_ref());
        let components = relative.components().collect::<Vec<_>>();
        if components.is_empty() {
            return Err(std::io::Error::other(
                "Delta object path does not name a file",
            ));
        }
        let mut directory = self.state.root_descriptor.try_clone()?;
        let mut traversed = PathBuf::new();
        for (index, component) in components.iter().enumerate() {
            let Component::Normal(name) = component else {
                return Err(std::io::Error::other(
                    "Delta descriptor path contains a non-normal component",
                ));
            };
            let final_component = index + 1 == components.len();
            let flags = if final_component {
                OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC
            } else {
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC
            };
            let opened = File::from(
                rustix::fs::openat(&directory, *name, flags, Mode::empty())
                    .map_err(std::io::Error::from)?,
            );
            if final_component {
                return Ok(opened);
            }
            traversed.push(name);
            directory = opened;
            #[cfg(test)]
            if let Some(hook) = &self.state.after_directory_open {
                (hook.0)(&self.state.root.join(&traversed));
            }
        }
        Err(std::io::Error::other(
            "Delta descriptor traversal did not reach a file",
        ))
    }

    fn open_relative_directory(&self, relative: &FsPath) -> std::io::Result<File> {
        let mut directory = self.state.root_descriptor.try_clone()?;
        for component in relative.components() {
            let Component::Normal(name) = component else {
                return Err(std::io::Error::other(
                    "Delta directory path contains a non-normal component",
                ));
            };
            directory = File::from(
                rustix::fs::openat(
                    &directory,
                    name,
                    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map_err(std::io::Error::from)?,
            );
        }
        Ok(directory)
    }

    fn record(&self, path: &Path, observed_bytes: u64) {
        self.state
            .audit
            .read_operations
            .fetch_add(1, Ordering::Relaxed);
        self.state
            .audit
            .observed_read_bytes
            .fetch_add(observed_bytes, Ordering::Relaxed);
        let mut paths = self.state.audit.read_paths.lock().unwrap();
        *paths.entry(path.to_string()).or_default() += 1;
    }

    fn deny_mutation(&self, operation: &str) -> object_store::Error {
        self.state
            .audit
            .denied_mutations
            .fetch_add(1, Ordering::Relaxed);
        object_store::Error::NotImplemented {
            operation: operation.to_owned(),
            implementer: "PrisenaDeltaLocalReadOnlyStore".to_owned(),
        }
    }

    fn list_objects(
        &self,
        prefix: Option<&Path>,
        offset: Option<&Path>,
    ) -> Vec<ObjectStoreResult<ObjectMeta>> {
        let relative = prefix.map_or_else(PathBuf::new, |prefix| PathBuf::from(prefix.as_ref()));
        if let Some(prefix) = prefix
            && let Err(error) = self.authorize_contained(prefix)
        {
            return vec![Err(error)];
        }
        let mut files = match walk_local_files(
            &self.state.root,
            &self.state.root_descriptor,
            &relative,
            #[cfg(test)]
            self.state.after_directory_open.clone(),
        ) {
            Ok(files) => files,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
            Err(error) => return vec![Err(store_error(error.to_string()))],
        };
        files.sort_by(|left, right| left.relative.cmp(&right.relative));
        files
            .into_iter()
            .filter_map(|listed| {
                let location =
                    match Path::parse(listed.relative.to_string_lossy().replace('\\', "/")) {
                        Ok(location) => location,
                        Err(error) => return Some(Err(store_error(error.to_string()))),
                    };
                if offset.is_some_and(|offset| location <= *offset) {
                    return None;
                }
                if let Err(error) = self.authorize(&location) {
                    return Some(Err(error));
                }
                Some(object_meta(location, &listed.metadata))
            })
            .collect()
    }
}

impl Display for LocalReadOnlyStore {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("PrisenaDeltaLocalReadOnlyStore")
    }
}

#[async_trait]
#[deny(clippy::missing_trait_methods)]
impl ObjectStore for LocalReadOnlyStore {
    async fn put_opts(
        &self,
        _location: &Path,
        _payload: PutPayload,
        _opts: PutOptions,
    ) -> ObjectStoreResult<PutResult> {
        Err(self.deny_mutation("put"))
    }

    async fn put_multipart_opts(
        &self,
        _location: &Path,
        _opts: PutMultipartOptions,
    ) -> ObjectStoreResult<Box<dyn MultipartUpload>> {
        Err(self.deny_mutation("put_multipart"))
    }

    async fn get_opts(&self, location: &Path, options: GetOptions) -> ObjectStoreResult<GetResult> {
        self.authorize(location)?;
        let store = self.clone();
        let location = location.clone();
        let audit_location = location.clone();
        let result = tokio::task::spawn_blocking(move || {
            let filesystem_path = store.state.root.join(location.as_ref());
            let mut file = store.open_relative_file(&location).map_err(|error| {
                if store.frozen_contains(&location) {
                    store_error(format!(
                        "admitted object {} could not be opened without following symlinks: {error}",
                        location
                    ))
                } else {
                    object_store::Error::NotFound {
                        path: filesystem_path.display().to_string(),
                        source: Box::new(error),
                    }
                }
            })?;
            let metadata = file
                .metadata()
                .map_err(|error| store_error(error.to_string()))?;
            if !metadata.is_file() {
                return Err(store_error(format!("object {} is not a regular file", location)));
            }
            store.validate_frozen_revision(&location, &mut file, &metadata)?;
            let meta = object_meta(location, &metadata)?;
            options.check_preconditions(&meta)?;
            if options.head {
                return Ok(GetResult {
                    payload: GetResultPayload::Stream(Box::pin(futures::stream::empty())),
                    meta,
                    range: 0..0,
                    attributes: Attributes::default(),
                });
            }
            let range = options
                .range
                .as_ref()
                .map(|range| range.as_range(meta.size))
                .transpose()
                .map_err(|error| store_error(error.to_string()))?
                .unwrap_or(0..meta.size);
            Ok(GetResult {
                payload: GetResultPayload::File(file, filesystem_path),
                meta,
                range,
                attributes: Attributes::default(),
            })
        })
        .await
        .map_err(|error| store_error(error.to_string()))??;
        self.record(
            &audit_location,
            result.range.end.saturating_sub(result.range.start),
        );
        Ok(result)
    }

    async fn get_ranges(
        &self,
        location: &Path,
        ranges: &[Range<u64>],
    ) -> ObjectStoreResult<Vec<Bytes>> {
        self.authorize(location)?;
        let store = self.clone();
        let location = location.clone();
        let audit_location = location.clone();
        let ranges = ranges.to_vec();
        let result = tokio::task::spawn_blocking(move || {
            let mut file = store.open_relative_file(&location).map_err(|error| {
                store_error(format!(
                    "object {} could not be opened without following symlinks: {error}",
                    location
                ))
            })?;
            let metadata = file
                .metadata()
                .map_err(|error| store_error(error.to_string()))?;
            if !metadata.is_file() {
                return Err(store_error(format!(
                    "object {} is not a regular file",
                    location
                )));
            }
            store.validate_frozen_revision(&location, &mut file, &metadata)?;
            let mut output = Vec::with_capacity(ranges.len());
            for range in ranges {
                if range.start > range.end || range.end > metadata.len() {
                    return Err(store_error(format!(
                        "range {}..{} is outside object {} with {} bytes",
                        range.start,
                        range.end,
                        location,
                        metadata.len()
                    )));
                }
                let length = usize::try_from(range.end - range.start)
                    .map_err(|_| store_error("Delta range is too large".to_owned()))?;
                file.seek(SeekFrom::Start(range.start))
                    .map_err(|error| store_error(error.to_string()))?;
                let mut bytes = vec![0_u8; length];
                file.read_exact(&mut bytes)
                    .map_err(|error| store_error(error.to_string()))?;
                output.push(Bytes::from(bytes));
            }
            Ok(output)
        })
        .await
        .map_err(|error| store_error(error.to_string()))??;
        let bytes = result.iter().fold(0_u64, |total, value| {
            total.saturating_add(u64::try_from(value.len()).unwrap_or(u64::MAX))
        });
        self.record(&audit_location, bytes);
        Ok(result)
    }

    fn delete_stream(
        &self,
        locations: BoxStream<'static, ObjectStoreResult<Path>>,
    ) -> BoxStream<'static, ObjectStoreResult<Path>> {
        self.state
            .audit
            .denied_mutations
            .fetch_add(1, Ordering::Relaxed);
        Box::pin(locations.map(|location| {
            location.and_then(|_| {
                Err(object_store::Error::NotImplemented {
                    operation: "delete".to_owned(),
                    implementer: "PrisenaDeltaLocalReadOnlyStore".to_owned(),
                })
            })
        }))
    }

    fn list(&self, prefix: Option<&Path>) -> BoxStream<'static, ObjectStoreResult<ObjectMeta>> {
        Box::pin(futures::stream::iter(self.list_objects(prefix, None)))
    }

    fn list_with_offset(
        &self,
        prefix: Option<&Path>,
        offset: &Path,
    ) -> BoxStream<'static, ObjectStoreResult<ObjectMeta>> {
        Box::pin(futures::stream::iter(
            self.list_objects(prefix, Some(offset)),
        ))
    }

    async fn list_with_delimiter(&self, prefix: Option<&Path>) -> ObjectStoreResult<ListResult> {
        let prefix_parts = prefix.map_or(0, |value| value.parts().count());
        let mut objects = Vec::new();
        let mut common_prefixes = BTreeSet::new();
        for result in self.list_objects(prefix, None) {
            let meta = result?;
            let parts: Vec<_> = meta.location.parts().collect();
            if parts.len() > prefix_parts + 1 {
                common_prefixes.insert(Path::from_iter(parts[..=prefix_parts].iter().cloned()));
            } else {
                objects.push(meta);
            }
        }
        Ok(ListResult {
            common_prefixes: common_prefixes.into_iter().collect(),
            objects,
        })
    }

    async fn copy_opts(
        &self,
        _from: &Path,
        _to: &Path,
        _options: CopyOptions,
    ) -> ObjectStoreResult<()> {
        Err(self.deny_mutation("copy"))
    }

    async fn rename_opts(
        &self,
        _from: &Path,
        _to: &Path,
        _options: RenameOptions,
    ) -> ObjectStoreResult<()> {
        Err(self.deny_mutation("rename"))
    }
}

fn store_error(message: String) -> object_store::Error {
    object_store::Error::Generic {
        store: "PrisenaDeltaLocalReadOnlyStore",
        source: Box::new(std::io::Error::other(message)),
    }
}

struct ListedFile {
    relative: PathBuf,
    metadata: Metadata,
}

fn walk_local_files(
    root: &FsPath,
    root_descriptor: &File,
    start: &FsPath,
    #[cfg(test)] after_directory_open: Option<TestHook>,
) -> std::io::Result<Vec<ListedFile>> {
    struct PendingDirectory {
        descriptor: File,
        relative: PathBuf,
    }

    let mut start_descriptor = root_descriptor.try_clone()?;
    let mut start_relative = PathBuf::new();
    for component in start.components() {
        let Component::Normal(name) = component else {
            return Err(std::io::Error::other(
                "Delta listing prefix contains a non-normal component",
            ));
        };
        start_descriptor = File::from(
            rustix::fs::openat(
                &start_descriptor,
                name,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(std::io::Error::from)?,
        );
        start_relative.push(name);
        #[cfg(test)]
        if let Some(hook) = &after_directory_open {
            (hook.0)(&root.join(&start_relative));
        }
    }
    let mut pending = vec![PendingDirectory {
        descriptor: start_descriptor,
        relative: start_relative,
    }];
    let mut files = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in rustix::fs::Dir::read_from(&directory.descriptor)? {
            let entry = entry.map_err(std::io::Error::from)?;
            let name = entry.file_name();
            if name.to_bytes() == b"." || name.to_bytes() == b".." {
                continue;
            }
            let descriptor = File::from(
                rustix::fs::openat(
                    &directory.descriptor,
                    name,
                    OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map_err(std::io::Error::from)?,
            );
            let metadata = descriptor.metadata()?;
            let relative = directory
                .relative
                .join(std::ffi::OsStr::from_bytes(name.to_bytes()));
            if metadata.is_dir() {
                pending.push(PendingDirectory {
                    descriptor,
                    relative: relative.clone(),
                });
                #[cfg(test)]
                if let Some(hook) = &after_directory_open {
                    (hook.0)(&root.join(&relative));
                }
            } else if metadata.is_file() {
                files.push(ListedFile { relative, metadata });
            } else {
                return Err(std::io::Error::other(format!(
                    "Delta table contains a non-file entry at {}",
                    root.join(relative).display()
                )));
            }
        }
    }
    Ok(files)
}

fn object_meta(location: Path, metadata: &Metadata) -> ObjectStoreResult<ObjectMeta> {
    let modified = metadata
        .modified()
        .map_err(|error| store_error(error.to_string()))?;
    Ok(ObjectMeta {
        location,
        last_modified: chrono::DateTime::<chrono::Utc>::from(modified),
        size: metadata.len(),
        e_tag: None,
        version: None,
    })
}

fn open_absolute_directory_no_follow(path: &FsPath) -> Result<File, String> {
    if !path.is_absolute() {
        return Err("Delta table root must be absolute".to_owned());
    }
    let mut directory = File::from(
        rustix::fs::openat(
            rustix::fs::CWD,
            FsPath::new("/"),
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|error| format!("could not open filesystem root: {error}"))?,
    );
    for component in path.components() {
        match component {
            Component::RootDir => continue,
            Component::Normal(name) => {
                directory = File::from(
                    rustix::fs::openat(
                        &directory,
                        name,
                        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                        Mode::empty(),
                    )
                    .map_err(|error| {
                        format!("could not open Delta root without following symlinks: {error}")
                    })?,
                );
            }
            _ => return Err("Delta table root contains a non-normal component".to_owned()),
        }
    }
    Ok(directory)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicBool, Ordering};

    use futures::TryStreamExt;
    use object_store::ObjectStoreExt;

    use super::*;

    struct RaceFixture {
        _root: tempfile::TempDir,
        _outside: tempfile::TempDir,
        store: LocalReadOnlyStore,
        swapped: Arc<AtomicBool>,
    }

    fn race_fixture() -> RaceFixture {
        let root = tempfile::tempdir().unwrap();
        let victim = root.path().join("victim");
        std::fs::create_dir(&victim).unwrap();
        std::fs::write(victim.join("data.parquet"), b"contained").unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("data.parquet"), b"outside!!").unwrap();

        let swapped = Arc::new(AtomicBool::new(false));
        let hook_root = root.path().canonicalize().unwrap();
        let hook_outside = outside.path().to_path_buf();
        let hook_swapped = Arc::clone(&swapped);
        let store = LocalReadOnlyStore::new(root.path())
            .unwrap()
            .with_open_hook(Arc::new(move |joined| {
                if joined == hook_root.join("victim") && !hook_swapped.swap(true, Ordering::SeqCst)
                {
                    std::fs::rename(hook_root.join("victim"), hook_root.join("victim-parked"))
                        .unwrap();
                    symlink(&hook_outside, hook_root.join("victim")).unwrap();
                }
            }));
        RaceFixture {
            _root: root,
            _outside: outside,
            store,
            swapped,
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn admitted_read_never_follows_a_directory_swapped_to_an_outside_symlink() {
        let fixture = race_fixture();

        let bytes = fixture
            .store
            .get(&Path::from("victim/data.parquet"))
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap();
        assert!(fixture.swapped.load(Ordering::SeqCst));
        assert_eq!(bytes.as_ref(), b"contained");
        assert!(
            fixture
                .store
                .get(&Path::from("victim/data.parquet"))
                .await
                .is_err()
        );
        assert_eq!(
            std::fs::read(fixture._outside.path().join("data.parquet")).unwrap(),
            b"outside!!"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn admitted_metadata_and_range_reads_are_pinned_during_a_symlink_swap() {
        let source_fixture = race_fixture();
        let (_, source_metadata, source_bytes) = source_fixture
            .store
            .read_source("victim/data.parquet")
            .unwrap();
        assert!(source_fixture.swapped.load(Ordering::SeqCst));
        assert_eq!(source_metadata.len(), 9);
        assert_eq!(source_bytes, b"contained");

        let metadata_fixture = race_fixture();
        let head = GetOptions {
            head: true,
            ..GetOptions::default()
        };
        let result = metadata_fixture
            .store
            .get_opts(&Path::from("victim/data.parquet"), head)
            .await
            .unwrap();
        assert!(metadata_fixture.swapped.load(Ordering::SeqCst));
        assert_eq!(result.meta.size, 9);
        assert_eq!(result.bytes().await.unwrap().len(), 0);

        let range_fixture = race_fixture();
        let ranges = range_fixture
            .store
            .get_ranges(&Path::from("victim/data.parquet"), &[1..5, 6..9])
            .await
            .unwrap();
        assert!(range_fixture.swapped.load(Ordering::SeqCst));
        assert_eq!(
            ranges,
            [Bytes::from_static(b"onta"), Bytes::from_static(b"ned")]
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn descriptor_listing_never_exposes_an_outside_member_after_a_symlink_swap() {
        let fixture = race_fixture();
        let listed = fixture.store.list(None).try_collect::<Vec<_>>().await;
        assert!(fixture.swapped.load(Ordering::SeqCst));
        if let Ok(listed) = listed {
            assert!(
                listed
                    .iter()
                    .all(|meta| !meta.location.as_ref().contains("outside"))
            );
            for meta in listed {
                if let Ok(result) = fixture.store.get(&meta.location).await {
                    assert_ne!(result.bytes().await.unwrap().as_ref(), b"outside!!");
                }
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn path_reopen_control_proves_the_race_fixture_can_escape() {
        let root = tempfile::tempdir().unwrap();
        let victim = root.path().join("victim");
        std::fs::create_dir(&victim).unwrap();
        std::fs::write(victim.join("data"), b"contained").unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("data"), b"outside!!").unwrap();
        let admitted = std::fs::canonicalize(victim.join("data")).unwrap();
        std::fs::rename(&victim, root.path().join("victim-parked")).unwrap();
        symlink(outside.path(), &victim).unwrap();
        assert_eq!(std::fs::read(admitted).unwrap(), b"outside!!");
    }
}
