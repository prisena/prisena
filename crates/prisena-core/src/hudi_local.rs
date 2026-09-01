use std::collections::BTreeSet;
use std::fmt;
use std::fs::File;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use futures_util::TryStreamExt;
use futures_util::stream::{self, BoxStream};
use object_store::path::Path;
use object_store::{
    Attributes, CopyOptions, Error, GetOptions, GetResult, GetResultPayload, ListResult,
    MultipartUpload, ObjectMeta, ObjectStore, PutMultipartOptions, PutOptions, PutPayload,
    PutResult, Result,
};

use prisena_model::{FileStamp, file_stamp};
use rustix::fs::{Mode, OFlags};

/// Caller-owned local adapter for one already-authorized Hudi table root.
///
/// Every positive observation is stamped with Prisena's accepted FileStamp;
/// conditional reads revalidate that exact stamp. Listings and reads reject
/// symlinks and paths outside the canonical root before Hudi sees them.
pub(crate) struct HudiLocalObjectStore {
    root: PathBuf,
    root_descriptor: Arc<File>,
    root_object_path: Path,
    max_entries: usize,
    #[cfg(test)]
    after_directory_queued: Option<ListingHook>,
}

#[cfg(test)]
type ListingHook = Arc<dyn Fn(&FsPath) + Send + Sync>;

impl fmt::Debug for HudiLocalObjectStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HudiLocalObjectStore")
            .field("root", &self.root)
            .field("root_object_path", &self.root_object_path)
            .field("max_entries", &self.max_entries)
            .finish_non_exhaustive()
    }
}

impl HudiLocalObjectStore {
    pub fn new(canonical_root: PathBuf, max_entries: usize) -> std::result::Result<Self, String> {
        if !canonical_root.is_absolute() || !canonical_root.is_dir() {
            return Err("Hudi local ObjectStore root must be a canonical directory".to_owned());
        }
        let root_descriptor = File::from(
            rustix::fs::openat(
                rustix::fs::CWD,
                &canonical_root,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|error| {
                format!("Could not open the Hudi root without following symlinks: {error}")
            })?,
        );
        if !root_descriptor
            .metadata()
            .map_err(|error| format!("Could not inspect the Hudi root descriptor: {error}"))?
            .is_dir()
        {
            return Err("Hudi local ObjectStore root descriptor is not a directory".to_owned());
        }
        let root_object_path = Path::from_absolute_path(&canonical_root)
            .map_err(|error| format!("Could not map Hudi root into ObjectStore: {error}"))?;
        if max_entries == 0 || max_entries > 1_000_000 {
            return Err(
                "Hudi local ObjectStore entry limit must be between 1 and 1000000".to_owned(),
            );
        }
        Ok(Self {
            root: canonical_root,
            root_descriptor: Arc::new(root_descriptor),
            root_object_path,
            max_entries,
            #[cfg(test)]
            after_directory_queued: None,
        })
    }

    #[cfg(test)]
    fn with_listing_hook(mut self, hook: ListingHook) -> Self {
        self.after_directory_queued = Some(hook);
        self
    }

    fn filesystem_path(&self, location: &Path) -> Result<PathBuf> {
        if !location.prefix_matches(&self.root_object_path) {
            return Err(store_error(format!(
                "Hudi ObjectStore path {} escapes {}",
                location, self.root_object_path
            )));
        }
        let path = PathBuf::from("/").join(location.to_string());
        Ok(path)
    }

    fn deny<T>(&self, operation: &str) -> Result<T> {
        Err(Error::NotImplemented {
            operation: operation.to_owned(),
            implementer: "Prisena Hudi read-only local adapter".to_owned(),
        })
    }
}

impl fmt::Display for HudiLocalObjectStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "prisena-hudi-local({})", self.root.display())
    }
}

#[async_trait]
impl ObjectStore for HudiLocalObjectStore {
    async fn put_opts(
        &self,
        _location: &Path,
        _payload: PutPayload,
        _options: PutOptions,
    ) -> Result<PutResult> {
        self.deny("put_opts")
    }

    async fn put_multipart_opts(
        &self,
        _location: &Path,
        _options: PutMultipartOptions,
    ) -> Result<Box<dyn MultipartUpload>> {
        self.deny("put_multipart_opts")
    }

    async fn get_opts(&self, location: &Path, options: GetOptions) -> Result<GetResult> {
        let filesystem_path = self.filesystem_path(location)?;
        let root = self.root.clone();
        let root_descriptor = Arc::clone(&self.root_descriptor);
        let relative_path = filesystem_path
            .strip_prefix(&root)
            .map_err(|_| store_error("Hudi read escaped the authorized root"))?
            .to_path_buf();
        let location = location.clone();
        tokio::task::spawn_blocking(move || {
            let file = open_no_follow(&root_descriptor, &relative_path).map_err(|source| {
                Error::NotFound {
                    path: filesystem_path.display().to_string(),
                    source: Box::new(std::io::Error::other(source)),
                }
            })?;
            let metadata = file
                .metadata()
                .map_err(|error| store_error(error.to_string()))?;
            if !metadata.is_file() {
                return Err(store_error("Hudi object is not a regular file"));
            }
            let meta = object_meta(location, &metadata)?;
            if let Some(version) = &options.version
                && meta.version.as_ref() != Some(version)
            {
                return Err(Error::Precondition {
                    path: meta.location.to_string(),
                    source: format!("object version does not match {version}").into(),
                });
            }
            options.check_preconditions(&meta)?;
            if options.head {
                return Ok(GetResult {
                    payload: GetResultPayload::Stream(Box::pin(stream::empty())),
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
        .map_err(|error| store_error(error.to_string()))?
    }

    fn delete_stream(
        &self,
        _locations: BoxStream<'static, Result<Path>>,
    ) -> BoxStream<'static, Result<Path>> {
        Box::pin(stream::once(async {
            Err(Error::NotImplemented {
                operation: "delete_stream".to_owned(),
                implementer: "Prisena Hudi read-only local adapter".to_owned(),
            })
        }))
    }

    fn list(&self, prefix: Option<&Path>) -> BoxStream<'static, Result<ObjectMeta>> {
        let prefix = prefix
            .cloned()
            .unwrap_or_else(|| self.root_object_path.clone());
        if !prefix.prefix_matches(&self.root_object_path)
            && !self.root_object_path.prefix_matches(&prefix)
        {
            return Box::pin(stream::once(async {
                Err(store_error("Hudi listing prefix escapes the table root"))
            }));
        }
        let root = self.root.clone();
        let root_descriptor = Arc::clone(&self.root_descriptor);
        let max_entries = self.max_entries;
        #[cfg(test)]
        let after_directory_queued = self.after_directory_queued.clone();
        Box::pin(async_stream::try_stream! {
            let objects = tokio::task::spawn_blocking(move || walk_files(
                &root,
                &root_descriptor,
                max_entries,
                #[cfg(test)]
                after_directory_queued,
            ))
                .await
                .map_err(|error| store_error(error.to_string()))?
                .map_err(store_error)?;
            for meta in objects {
                if meta.location.prefix_matches(&prefix) {
                    yield meta;
                }
            }
        })
    }

    async fn list_with_delimiter(&self, prefix: Option<&Path>) -> Result<ListResult> {
        let effective = prefix
            .cloned()
            .unwrap_or_else(|| self.root_object_path.clone());
        let listed = self.list(Some(&effective)).try_collect::<Vec<_>>().await?;
        let mut objects = Vec::new();
        let mut common_prefixes = BTreeSet::new();
        for meta in listed {
            let Some(mut suffix) = meta.location.prefix_match(&effective) else {
                return Err(store_error("Hudi delimiter listing escaped its prefix"));
            };
            let Some(first) = suffix.next() else {
                continue;
            };
            let nested = suffix.next().is_some();
            drop(suffix);
            if nested {
                common_prefixes.insert(effective.clone().join(first));
            } else {
                objects.push(meta);
            }
        }
        Ok(ListResult {
            common_prefixes: common_prefixes.into_iter().collect(),
            objects,
        })
    }

    async fn copy_opts(&self, _from: &Path, _to: &Path, _options: CopyOptions) -> Result<()> {
        self.deny("copy_opts")
    }
}

fn walk_files(
    root: &FsPath,
    root_descriptor: &File,
    max_entries: usize,
    #[cfg(test)] after_directory_queued: Option<ListingHook>,
) -> std::result::Result<Vec<ObjectMeta>, String> {
    struct PendingDirectory {
        descriptor: File,
        relative_path: PathBuf,
    }

    let mut pending = vec![PendingDirectory {
        descriptor: root_descriptor
            .try_clone()
            .map_err(|error| format!("Could not clone the Hudi root descriptor: {error}"))?,
        relative_path: PathBuf::new(),
    }];
    let mut files = Vec::with_capacity(max_entries.min(16_384));
    let mut observed_entries = 0_usize;
    while let Some(directory) = pending.pop() {
        let entries = rustix::fs::Dir::read_from(&directory.descriptor)
            .map_err(|error| format!("Could not list Hudi directory descriptor: {error}"))?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("Could not list Hudi entry: {error}"))?;
            let name = entry.file_name();
            if name.to_bytes() == b"." || name.to_bytes() == b".." {
                continue;
            }
            observed_entries = observed_entries
                .checked_add(1)
                .ok_or_else(|| "Hudi local listing entry count overflowed".to_owned())?;
            if observed_entries > max_entries {
                return Err(format!(
                    "Hudi local listing exceeded its {max_entries}-entry Open limit"
                ));
            }
            let descriptor = File::from(
                rustix::fs::openat(
                    &directory.descriptor,
                    name,
                    OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map_err(|error| {
                    format!("Could not open Hudi entry without following symlinks: {error}")
                })?,
            );
            let metadata = descriptor
                .metadata()
                .map_err(|error| format!("Could not inspect Hudi entry descriptor: {error}"))?;
            let relative_path = directory
                .relative_path
                .join(std::ffi::OsStr::from_bytes(name.to_bytes()));
            let path = root.join(&relative_path);
            if metadata.is_dir() {
                pending.push(PendingDirectory {
                    descriptor,
                    relative_path,
                });
                #[cfg(test)]
                if let Some(hook) = &after_directory_queued {
                    hook(&path);
                }
            } else if metadata.is_file() {
                let location = Path::from_absolute_path(&path)
                    .map_err(|error| format!("Could not map Hudi entry path: {error}"))?;
                files.push(object_meta(location, &metadata).map_err(|error| error.to_string())?);
            } else {
                return Err(format!(
                    "Hudi table contains a non-file entry, which is not admitted: {}",
                    path.display()
                ));
            }
        }
    }
    files.sort_by(|left, right| left.location.cmp(&right.location));
    Ok(files)
}

fn object_meta(location: Path, metadata: &std::fs::Metadata) -> Result<ObjectMeta> {
    let stamp = file_stamp(metadata).map_err(store_error)?;
    let revision = file_stamp_revision(stamp);
    let last_modified = metadata
        .modified()
        .map(chrono::DateTime::<chrono::Utc>::from)
        .map_err(|error| store_error(error.to_string()))?;
    Ok(ObjectMeta {
        location,
        last_modified,
        size: stamp.bytes,
        e_tag: Some(revision.clone()),
        version: Some(revision),
    })
}

fn file_stamp_revision(stamp: FileStamp) -> String {
    format!("stamp:{}:{}", stamp.bytes, stamp.modified_nanos)
}

fn open_no_follow(root_descriptor: &File, relative: &FsPath) -> std::result::Result<File, String> {
    let components = relative.components().collect::<Vec<_>>();
    if components.is_empty() {
        return Err("Hudi ObjectStore cannot open the table directory as a file".to_owned());
    }
    let mut directory = root_descriptor
        .try_clone()
        .map_err(|error| format!("Could not clone the Hudi root descriptor: {error}"))?;
    for (index, component) in components.iter().enumerate() {
        let std::path::Component::Normal(name) = component else {
            return Err("Hudi descriptor-relative path contains a non-normal component".to_owned());
        };
        let final_component = index + 1 == components.len();
        let flags = if final_component {
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC
        } else {
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC
        };
        let descriptor =
            rustix::fs::openat(&directory, *name, flags, Mode::empty()).map_err(|error| {
                format!("Could not open Hudi path without following symlinks: {error}")
            })?;
        let opened = File::from(descriptor);
        if final_component {
            return Ok(opened);
        }
        directory = opened;
    }
    Err("Hudi descriptor-relative open did not reach a file".to_owned())
}

fn store_error(message: impl Into<String>) -> Error {
    Error::Generic {
        store: "prisena-hudi-local",
        source: Box::new(std::io::Error::other(message.into())),
    }
}

#[cfg(test)]
mod tests {
    use futures_util::TryStreamExt;
    use object_store::ObjectStoreExt;

    use super::*;

    fn root() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join(".hoodie")).unwrap();
        std::fs::write(
            root.path().join(".hoodie/hoodie.properties"),
            "hoodie.table.version=6",
        )
        .unwrap();
        root
    }

    #[tokio::test]
    async fn listing_stops_before_allocating_beyond_the_native_entry_limit() {
        let root = root();
        std::fs::write(root.path().join("a"), "a").unwrap();
        std::fs::write(root.path().join("b"), "b").unwrap();
        let canonical = root.path().canonicalize().unwrap();
        let store = HudiLocalObjectStore::new(canonical, 2).unwrap();
        assert!(store.list(None).try_collect::<Vec<_>>().await.is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn positive_reads_reject_symlink_members() {
        use std::os::unix::fs::symlink;

        let root = root();
        let outside = tempfile::NamedTempFile::new().unwrap();
        symlink(outside.path(), root.path().join("linked.parquet")).unwrap();
        let canonical = root.path().canonicalize().unwrap();
        let store = HudiLocalObjectStore::new(canonical.clone(), 10).unwrap();
        let location = Path::from_absolute_path(canonical.join("linked.parquet")).unwrap();
        assert!(store.get(&location).await.is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn recursive_listing_symlink_swap_never_observes_outside_metadata_or_bytes() {
        use std::os::unix::fs::symlink;
        use std::sync::atomic::{AtomicBool, Ordering};

        let root = root();
        let victim = root.path().join("victim");
        let parked = root.path().join("victim-parked");
        std::fs::create_dir(&victim).unwrap();
        std::fs::write(victim.join("inside"), b"inside").unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret"), b"outside-secret").unwrap();

        let canonical = root.path().canonicalize().unwrap();
        let swapped = Arc::new(AtomicBool::new(false));
        let hook_root = canonical.clone();
        let hook_outside = outside.path().to_path_buf();
        let hook_swapped = Arc::clone(&swapped);
        let hook = Arc::new(move |queued: &FsPath| {
            if queued == hook_root.join("victim") && !hook_swapped.swap(true, Ordering::SeqCst) {
                std::fs::rename(hook_root.join("victim"), hook_root.join("victim-parked")).unwrap();
                symlink(&hook_outside, hook_root.join("victim")).unwrap();
            }
        });

        let store = HudiLocalObjectStore::new(canonical, 20)
            .unwrap()
            .with_listing_hook(hook);
        let listed = store.list(None).try_collect::<Vec<_>>().await;
        assert!(swapped.load(Ordering::SeqCst));
        if let Ok(listed) = listed {
            assert!(
                listed
                    .iter()
                    .all(|meta| !meta.location.as_ref().ends_with("/secret"))
            );
            for meta in listed {
                if let Ok(result) = store.get(&meta.location).await {
                    assert_ne!(result.bytes().await.unwrap().as_ref(), b"outside-secret");
                }
            }
        }

        std::fs::remove_file(root.path().join("victim")).unwrap();
        std::fs::rename(parked, victim).unwrap();
    }
}
