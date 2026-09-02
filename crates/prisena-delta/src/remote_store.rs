use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{Display, Formatter};
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bytes::Bytes;
use futures::StreamExt;
use futures::stream::BoxStream;
use object_store::path::Path;
use object_store::{
    CopyOptions, GetOptions, GetResult, ListResult, MultipartUpload, ObjectMeta, ObjectStore,
    ObjectStoreExt, PutMultipartOptions, PutOptions, PutPayload, PutResult, RenameOptions,
    Result as ObjectStoreResult,
};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RemoteFrozenRevision {
    pub bytes: u64,
    pub e_tag: Option<String>,
    pub version: Option<String>,
    pub content_sha256: Option<String>,
}

impl RemoteFrozenRevision {
    pub fn from_meta(meta: &ObjectMeta, content_sha256: Option<String>) -> Self {
        Self {
            bytes: meta.size,
            e_tag: meta.e_tag.clone(),
            version: meta.version.clone(),
            content_sha256,
        }
    }

    fn agrees_with_meta(&self, meta: &ObjectMeta) -> bool {
        self.bytes == meta.size
            && self
                .e_tag
                .as_ref()
                .is_none_or(|expected| meta.e_tag.as_ref() == Some(expected))
            && self
                .version
                .as_ref()
                .is_none_or(|expected| meta.version.as_ref() == Some(expected))
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct StoreAuditSnapshot {
    pub read_operations: u64,
    pub read_paths: BTreeMap<String, u64>,
    #[cfg(test)]
    pub read_bytes_by_path: BTreeMap<String, u64>,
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
    #[cfg(test)]
    read_bytes_by_path: Mutex<BTreeMap<String, u64>>,
}

#[derive(Debug)]
struct RemoteStoreState {
    inner: Arc<dyn ObjectStore>,
    root_prefix: Path,
    admitted: Mutex<Option<BTreeMap<String, RemoteFrozenRevision>>>,
    negative_observations: Mutex<BTreeSet<String>>,
    audit: StoreAudit,
}

/// Contained, caller-owned, read-only ObjectStore adapter.
///
/// The adapter creates no credentials and discovers no backend. Before
/// publication it permits reads only below `root_prefix`. `freeze` replaces
/// that mode with the exact provider inventory plus explicit negative
/// observations. Every mutation is rejected without reaching the caller's
/// store.
#[derive(Clone, Debug)]
pub(crate) struct RemoteReadOnlyStore {
    state: Arc<RemoteStoreState>,
}

impl RemoteReadOnlyStore {
    pub fn new(inner: Arc<dyn ObjectStore>, root_prefix: Path) -> Result<Self, String> {
        if root_prefix.is_root() {
            return Err(
                "remote Delta table root prefix must not be the object-store root".to_owned(),
            );
        }
        Ok(Self {
            state: Arc::new(RemoteStoreState {
                inner,
                root_prefix,
                admitted: Mutex::new(None),
                negative_observations: Mutex::new(BTreeSet::new()),
                audit: StoreAudit::default(),
            }),
        })
    }

    pub fn root_prefix(&self) -> &Path {
        &self.state.root_prefix
    }

    pub fn freeze(
        &self,
        objects: impl IntoIterator<Item = (Path, RemoteFrozenRevision)>,
        negative_observations: impl IntoIterator<Item = Path>,
    ) -> Result<(), String> {
        let mut inventory = BTreeMap::new();
        for (path, revision) in objects {
            self.authorize_contained(&path)
                .map_err(|error| error.to_string())?;
            if revision.e_tag.is_none()
                && revision.version.is_none()
                && revision.content_sha256.is_none()
            {
                return Err(format!(
                    "provider inventory path {path} has no ObjectMeta version, ETag, or bounded content digest"
                ));
            }
            inventory.insert(path.to_string(), revision);
        }
        let negatives: BTreeSet<_> = negative_observations
            .into_iter()
            .map(|path| {
                self.authorize_contained(&path)
                    .map_err(|error| error.to_string())?;
                if inventory.contains_key(path.as_ref()) {
                    return Err(format!(
                        "negative observation {path} is also in the positive provider inventory"
                    ));
                }
                Ok(path.to_string())
            })
            .collect::<Result<_, String>>()?;
        let mut admitted = self.state.admitted.lock().unwrap();
        if admitted.is_some() {
            return Err("Delta provider inventory is already frozen".to_owned());
        }
        *admitted = Some(inventory);
        *self.state.negative_observations.lock().unwrap() = negatives;
        Ok(())
    }

    pub fn audit(&self) -> StoreAuditSnapshot {
        StoreAuditSnapshot {
            read_operations: self.state.audit.read_operations.load(Ordering::Relaxed),
            read_paths: self.state.audit.read_paths.lock().unwrap().clone(),
            #[cfg(test)]
            read_bytes_by_path: self.state.audit.read_bytes_by_path.lock().unwrap().clone(),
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

    pub async fn validate_frozen_inventory(&self) -> Result<(), String> {
        let inventory = self
            .state
            .admitted
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "Delta provider inventory is not frozen".to_owned())?;
        for (path, revision) in inventory {
            let path = Path::parse(path).map_err(|error| error.to_string())?;
            self.validate_revision(&path, &revision)
                .await
                .map_err(|error| error.to_string())?;
        }
        let negatives = self.state.negative_observations.lock().unwrap().clone();
        for path in negatives {
            let path = Path::parse(path).map_err(|error| error.to_string())?;
            let observation = self.state.inner.head(&path).await;
            self.record(&path, 0);
            match observation {
                Err(object_store::Error::NotFound { .. }) => {}
                Ok(_) => {
                    self.record_revision_drift();
                    return Err(format!(
                        "object {path} appeared after its negative Delta revision observation"
                    ));
                }
                Err(error) => return Err(error.to_string()),
            }
        }
        Ok(())
    }

    fn authorize_contained(&self, path: &Path) -> ObjectStoreResult<()> {
        if path.prefix_matches(&self.state.root_prefix) {
            Ok(())
        } else {
            Err(store_error(format!(
                "read path {path} is outside the authorized remote Delta table root {}",
                self.state.root_prefix
            )))
        }
    }

    fn expected_revision(&self, path: &Path) -> ObjectStoreResult<Option<RemoteFrozenRevision>> {
        self.authorize_contained(path)?;
        let admitted = self.state.admitted.lock().unwrap();
        let Some(admitted) = admitted.as_ref() else {
            return Ok(None);
        };
        let Some(revision) = admitted.get(path.as_ref()) else {
            self.state
                .audit
                .denied_unadmitted_reads
                .fetch_add(1, Ordering::Relaxed);
            return Err(store_error(format!(
                "read path {path} is outside the frozen Delta provider inventory"
            )));
        };
        Ok(Some(revision.clone()))
    }

    async fn validate_revision(
        &self,
        path: &Path,
        expected: &RemoteFrozenRevision,
    ) -> ObjectStoreResult<ObjectMeta> {
        let head = self.state.inner.head(path).await;
        self.record(path, 0);
        let meta = match head {
            Ok(meta) => meta,
            Err(error) => {
                self.record_revision_drift();
                return Err(store_error(format!(
                    "could not re-observe frozen Delta object {path}: {error}"
                )));
            }
        };
        if !expected.agrees_with_meta(&meta) {
            self.record_revision_drift();
            return Err(store_error(format!(
                "object {path} changed after the Delta provider inventory was frozen"
            )));
        }
        if let Some(expected_sha256) = expected.content_sha256.as_ref() {
            let mut options = GetOptions::default();
            options.if_match.clone_from(&expected.e_tag);
            options.version.clone_from(&expected.version);
            let result = match self.state.inner.get_opts(path, options).await {
                Ok(result) => result,
                Err(error) => {
                    self.record(path, 0);
                    return Err(error);
                }
            };
            if !expected.agrees_with_meta(&result.meta) {
                self.record_revision_drift();
                return Err(store_error(format!(
                    "object {path} changed while its bounded Delta evidence was re-read"
                )));
            }
            let bytes = result.bytes().await?;
            self.record(path, u64::try_from(bytes.len()).unwrap_or(u64::MAX));
            if u64::try_from(bytes.len()).unwrap_or(u64::MAX) != expected.bytes
                || format!("{:x}", Sha256::digest(&bytes)) != *expected_sha256
            {
                self.record_revision_drift();
                return Err(store_error(format!(
                    "object {path} content changed after the Delta provider inventory was frozen"
                )));
            }
        }
        Ok(meta)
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
        #[cfg(test)]
        {
            let mut bytes = self.state.audit.read_bytes_by_path.lock().unwrap();
            *bytes.entry(path.to_string()).or_default() += observed_bytes;
        }
    }

    fn record_revision_drift(&self) {
        self.state
            .audit
            .denied_revision_drifts
            .fetch_add(1, Ordering::Relaxed);
    }

    fn deny_mutation(&self, operation: &str) -> object_store::Error {
        self.state
            .audit
            .denied_mutations
            .fetch_add(1, Ordering::Relaxed);
        object_store::Error::NotImplemented {
            operation: operation.to_owned(),
            implementer: "PrisenaDeltaRemoteReadOnlyStore".to_owned(),
        }
    }

    async fn validate_meta_for_read(
        &self,
        path: &Path,
    ) -> ObjectStoreResult<Option<RemoteFrozenRevision>> {
        let expected = self.expected_revision(path)?;
        if let Some(revision) = expected.as_ref() {
            self.validate_revision(path, revision).await?;
        }
        Ok(expected)
    }

    fn check_returned_meta(
        &self,
        path: &Path,
        actual: &ObjectMeta,
        expected: Option<&RemoteFrozenRevision>,
    ) -> ObjectStoreResult<()> {
        if expected.is_some_and(|expected| !expected.agrees_with_meta(actual)) {
            self.record_revision_drift();
            return Err(store_error(format!(
                "object {path} changed while the frozen Delta object was read"
            )));
        }
        Ok(())
    }

    fn map_list_stream(
        &self,
        stream: BoxStream<'static, ObjectStoreResult<ObjectMeta>>,
    ) -> BoxStream<'static, ObjectStoreResult<ObjectMeta>> {
        let store = self.clone();
        stream
            .then(move |result| {
                let store = store.clone();
                async move {
                    let meta = result?;
                    let expected = store.expected_revision(&meta.location)?;
                    store.check_returned_meta(&meta.location, &meta, expected.as_ref())?;
                    store.record(&meta.location, 0);
                    Ok(meta)
                }
            })
            .boxed()
    }
}

impl Display for RemoteReadOnlyStore {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("PrisenaDeltaRemoteReadOnlyStore")
    }
}

#[async_trait]
#[deny(clippy::missing_trait_methods)]
impl ObjectStore for RemoteReadOnlyStore {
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

    async fn get_opts(
        &self,
        location: &Path,
        mut options: GetOptions,
    ) -> ObjectStoreResult<GetResult> {
        let is_head = options.head;
        let expected = self.validate_meta_for_read(location).await?;
        if let Some(expected) = expected.as_ref() {
            if options.if_match.is_none() {
                options.if_match.clone_from(&expected.e_tag);
            }
            if options.version.is_none() {
                options.version.clone_from(&expected.version);
            }
        }
        let result = match self.state.inner.get_opts(location, options).await {
            Ok(result) => result,
            Err(error) => {
                self.record(location, 0);
                return Err(error);
            }
        };
        self.check_returned_meta(location, &result.meta, expected.as_ref())?;
        self.record(
            location,
            if is_head || result.range.is_empty() {
                0
            } else {
                result.range.end - result.range.start
            },
        );
        Ok(result)
    }

    async fn get_ranges(
        &self,
        location: &Path,
        ranges: &[Range<u64>],
    ) -> ObjectStoreResult<Vec<Bytes>> {
        let expected = self.validate_meta_for_read(location).await?;
        let mut result = Vec::with_capacity(ranges.len());
        for range in ranges {
            let mut options = GetOptions::default().with_range(Some(range.clone()));
            if let Some(expected) = expected.as_ref() {
                options.if_match.clone_from(&expected.e_tag);
                options.version.clone_from(&expected.version);
            }
            let response = self.state.inner.get_opts(location, options).await?;
            self.check_returned_meta(location, &response.meta, expected.as_ref())?;
            result.push(response.bytes().await?);
        }
        let bytes = result.iter().fold(0_u64, |total, value| {
            total.saturating_add(u64::try_from(value.len()).unwrap_or(u64::MAX))
        });
        self.record(location, bytes);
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
                    implementer: "PrisenaDeltaRemoteReadOnlyStore".to_owned(),
                })
            })
        }))
    }

    fn list(&self, prefix: Option<&Path>) -> BoxStream<'static, ObjectStoreResult<ObjectMeta>> {
        let prefix = prefix.unwrap_or(self.root_prefix());
        if let Err(error) = self.authorize_contained(prefix) {
            return Box::pin(futures::stream::once(async move { Err(error) }));
        }
        self.map_list_stream(self.state.inner.list(Some(prefix)))
    }

    fn list_with_offset(
        &self,
        prefix: Option<&Path>,
        offset: &Path,
    ) -> BoxStream<'static, ObjectStoreResult<ObjectMeta>> {
        let prefix = prefix.unwrap_or(self.root_prefix());
        if let Err(error) = self
            .authorize_contained(prefix)
            .and_then(|_| self.authorize_contained(offset))
        {
            return Box::pin(futures::stream::once(async move { Err(error) }));
        }
        self.map_list_stream(self.state.inner.list_with_offset(Some(prefix), offset))
    }

    async fn list_with_delimiter(&self, prefix: Option<&Path>) -> ObjectStoreResult<ListResult> {
        let prefix = prefix.unwrap_or(self.root_prefix());
        self.authorize_contained(prefix)?;
        let result = self.state.inner.list_with_delimiter(Some(prefix)).await?;
        let mut objects = Vec::with_capacity(result.objects.len());
        for meta in result.objects {
            let expected = self.expected_revision(&meta.location)?;
            self.check_returned_meta(&meta.location, &meta, expected.as_ref())?;
            self.record(&meta.location, 0);
            objects.push(meta);
        }
        let common_prefixes = result
            .common_prefixes
            .into_iter()
            .map(|path| {
                self.authorize_contained(&path)?;
                Ok(path)
            })
            .collect::<ObjectStoreResult<_>>()?;
        Ok(ListResult {
            common_prefixes,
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

pub(crate) fn store_error(message: String) -> object_store::Error {
    object_store::Error::Generic {
        store: "PrisenaDeltaRemoteReadOnlyStore",
        source: Box::new(std::io::Error::other(message)),
    }
}
