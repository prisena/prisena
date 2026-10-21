//! Excluded published Delta/DF55 route probe; never application source authority.

pub mod fixtures;

use std::fmt::{Debug, Display, Formatter};
use std::ops::Range;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use bytes::Bytes;
use futures::StreamExt;
use futures::stream::BoxStream;
use object_store::path::Path;
use object_store::{
    CopyOptions, GetOptions, GetResult, ListResult, MultipartUpload, ObjectMeta, ObjectStore,
    PutMultipartOptions, PutOptions, PutPayload, PutResult, RenameOptions,
    Result as ObjectStoreResult,
};
use url::Url;

/// Caller-owned capability boundary used by every correctness query in this
/// spike. It delegates reads, audits exact paths and fails all mutations.
#[derive(Debug)]
pub struct ReadOnlyAuditStore {
    inner: Arc<dyn ObjectStore>,
    read_paths: Mutex<Vec<String>>,
    denied_mutations: AtomicUsize,
}

impl ReadOnlyAuditStore {
    pub fn new(inner: Arc<dyn ObjectStore>) -> Self {
        Self {
            inner,
            read_paths: Mutex::new(Vec::new()),
            denied_mutations: AtomicUsize::new(0),
        }
    }

    pub fn read_paths(&self) -> Vec<String> {
        self.read_paths.lock().unwrap().clone()
    }

    pub fn denied_mutations(&self) -> usize {
        self.denied_mutations.load(Ordering::Relaxed)
    }

    fn record(&self, path: &Path) {
        self.read_paths.lock().unwrap().push(path.to_string());
    }

    fn mutation_denied(&self, operation: &str) -> object_store::Error {
        self.denied_mutations.fetch_add(1, Ordering::Relaxed);
        object_store::Error::NotImplemented {
            operation: operation.to_owned(),
            implementer: "PrisenaDeltaPluginReadOnlyAuditStore".to_owned(),
        }
    }
}

impl Display for ReadOnlyAuditStore {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("PrisenaDeltaPluginReadOnlyAuditStore")
    }
}

#[async_trait]
#[deny(clippy::missing_trait_methods)]
impl ObjectStore for ReadOnlyAuditStore {
    async fn put_opts(
        &self,
        _location: &Path,
        _payload: PutPayload,
        _opts: PutOptions,
    ) -> ObjectStoreResult<PutResult> {
        Err(self.mutation_denied("put"))
    }

    async fn put_multipart_opts(
        &self,
        _location: &Path,
        _opts: PutMultipartOptions,
    ) -> ObjectStoreResult<Box<dyn MultipartUpload>> {
        Err(self.mutation_denied("put_multipart"))
    }

    async fn get_opts(&self, location: &Path, options: GetOptions) -> ObjectStoreResult<GetResult> {
        self.record(location);
        self.inner.get_opts(location, options).await
    }

    async fn get_ranges(
        &self,
        location: &Path,
        ranges: &[Range<u64>],
    ) -> ObjectStoreResult<Vec<Bytes>> {
        self.record(location);
        self.inner.get_ranges(location, ranges).await
    }

    fn delete_stream(
        &self,
        locations: BoxStream<'static, ObjectStoreResult<Path>>,
    ) -> BoxStream<'static, ObjectStoreResult<Path>> {
        self.denied_mutations.fetch_add(1, Ordering::Relaxed);
        Box::pin(locations.map(|location| {
            location.and_then(|_| {
                Err(object_store::Error::NotImplemented {
                    operation: "delete".to_owned(),
                    implementer: "PrisenaDeltaPluginReadOnlyAuditStore".to_owned(),
                })
            })
        }))
    }

    fn list(&self, prefix: Option<&Path>) -> BoxStream<'static, ObjectStoreResult<ObjectMeta>> {
        if let Some(prefix) = prefix {
            self.record(prefix);
        }
        self.inner.list(prefix)
    }

    fn list_with_offset(
        &self,
        prefix: Option<&Path>,
        offset: &Path,
    ) -> BoxStream<'static, ObjectStoreResult<ObjectMeta>> {
        self.record(offset);
        self.inner.list_with_offset(prefix, offset)
    }

    async fn list_with_delimiter(&self, prefix: Option<&Path>) -> ObjectStoreResult<ListResult> {
        if let Some(prefix) = prefix {
            self.record(prefix);
        }
        self.inner.list_with_delimiter(prefix).await
    }

    async fn copy_opts(
        &self,
        _from: &Path,
        _to: &Path,
        _options: CopyOptions,
    ) -> ObjectStoreResult<()> {
        Err(self.mutation_denied("copy"))
    }

    async fn rename_opts(
        &self,
        _from: &Path,
        _to: &Path,
        _options: RenameOptions,
    ) -> ObjectStoreResult<()> {
        Err(self.mutation_denied("rename"))
    }
}

pub fn build_versioned_with_caller_store(
    store: Arc<dyn ObjectStore>,
    location: Url,
    version: u64,
) -> Result<deltalake::DeltaTable, deltalake::DeltaTableError> {
    deltalake::DeltaTableBuilder::from_url(location.clone())?
        .with_storage_backend(store, location)
        .with_version(version)
        .build()
}

fn accepts_workspace_provider<T: datafusion::catalog::TableProvider>() {}

/// Compile assertion for published Delta 1.1.2 with exact DataFusion 55.1.0.
pub fn assert_published_provider_is_df55() {
    accepts_workspace_provider::<deltalake::delta_datafusion::DeltaScanNext>();
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use futures::{StreamExt, TryStreamExt};
    use object_store::{
        CopyOptions, ObjectStore, ObjectStoreExt, PutMultipartOptions, RenameOptions,
        memory::InMemory, path::Path,
    };

    #[test]
    fn published_release_exposes_a_df55_provider() {
        super::assert_published_provider_is_df55();
    }

    #[tokio::test]
    async fn every_mutation_surface_is_denied_without_touching_the_seed() {
        let seed = Arc::new(InMemory::new());
        let path = Path::from("seed");
        seed.put(&path, "original".into()).await.unwrap();
        let audit = super::ReadOnlyAuditStore::new(seed.clone());
        assert!(audit.put(&path, "replacement".into()).await.is_err());
        assert!(
            audit
                .put_multipart_opts(&path, PutMultipartOptions::default())
                .await
                .is_err()
        );
        assert!(
            audit
                .copy_opts(&path, &Path::from("copy"), CopyOptions::default())
                .await
                .is_err()
        );
        assert!(
            audit
                .rename_opts(&path, &Path::from("renamed"), RenameOptions::default())
                .await
                .is_err()
        );
        assert!(
            audit
                .delete_stream(futures::stream::iter([Ok(path.clone())]).boxed())
                .try_collect::<Vec<_>>()
                .await
                .is_err()
        );
        assert_eq!(audit.denied_mutations(), 5);
        assert_eq!(
            seed.get(&path).await.unwrap().bytes().await.unwrap(),
            "original"
        );
    }
}
