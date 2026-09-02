//! Compile/runtime evidence for the published `deltalake` 0.32.4 route.

use std::fmt::{Debug, Display, Formatter};
use std::ops::Range;
use std::sync::Arc;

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

/// A capability wrapper suitable for testing the exact seam Prisena needs:
/// all reads go to the caller's store and every mutation fails closed.
#[derive(Debug)]
pub struct ReadOnlyObjectStore {
    inner: Arc<dyn ObjectStore>,
}

impl ReadOnlyObjectStore {
    pub fn new(inner: Arc<dyn ObjectStore>) -> Self {
        Self { inner }
    }

    fn mutation_denied(operation: &str) -> object_store::Error {
        object_store::Error::NotImplemented {
            operation: operation.to_owned(),
            implementer: "PrisenaDeltaReadOnlyObjectStore".to_owned(),
        }
    }
}

impl Display for ReadOnlyObjectStore {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("PrisenaDeltaReadOnlyObjectStore")
    }
}

#[async_trait]
#[deny(clippy::missing_trait_methods)]
impl ObjectStore for ReadOnlyObjectStore {
    async fn put_opts(
        &self,
        _location: &Path,
        _payload: PutPayload,
        _opts: PutOptions,
    ) -> ObjectStoreResult<PutResult> {
        Err(Self::mutation_denied("put"))
    }

    async fn put_multipart_opts(
        &self,
        _location: &Path,
        _opts: PutMultipartOptions,
    ) -> ObjectStoreResult<Box<dyn MultipartUpload>> {
        Err(Self::mutation_denied("put_multipart"))
    }

    async fn get_opts(&self, location: &Path, options: GetOptions) -> ObjectStoreResult<GetResult> {
        self.inner.get_opts(location, options).await
    }

    async fn get_ranges(
        &self,
        location: &Path,
        ranges: &[Range<u64>],
    ) -> ObjectStoreResult<Vec<Bytes>> {
        self.inner.get_ranges(location, ranges).await
    }

    fn delete_stream(
        &self,
        locations: BoxStream<'static, ObjectStoreResult<Path>>,
    ) -> BoxStream<'static, ObjectStoreResult<Path>> {
        Box::pin(
            locations.map(|location| location.and_then(|_| Err(Self::mutation_denied("delete")))),
        )
    }

    fn list(&self, prefix: Option<&Path>) -> BoxStream<'static, ObjectStoreResult<ObjectMeta>> {
        self.inner.list(prefix)
    }

    fn list_with_offset(
        &self,
        prefix: Option<&Path>,
        offset: &Path,
    ) -> BoxStream<'static, ObjectStoreResult<ObjectMeta>> {
        self.inner.list_with_offset(prefix, offset)
    }

    async fn list_with_delimiter(&self, prefix: Option<&Path>) -> ObjectStoreResult<ListResult> {
        self.inner.list_with_delimiter(prefix).await
    }

    async fn copy_opts(
        &self,
        _from: &Path,
        _to: &Path,
        _options: CopyOptions,
    ) -> ObjectStoreResult<()> {
        Err(Self::mutation_denied("copy"))
    }

    async fn rename_opts(
        &self,
        _from: &Path,
        _to: &Path,
        _options: RenameOptions,
    ) -> ObjectStoreResult<()> {
        Err(Self::mutation_denied("rename"))
    }
}

/// Compile-level proof that the exact published API accepts a caller-owned
/// `object_store` 0.13.2 backend and preserves it behind the Delta log store.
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

/// Build delta-rs's snapshot-aware provider rather than substituting a generic
/// Parquet `ListingTable`.
pub async fn build_df53_provider(
    table: &deltalake::DeltaTable,
) -> datafusion53::error::Result<Arc<dyn datafusion53::catalog::TableProvider>> {
    table.table_provider().await
}

/// The published Delta scan is a DataFusion 53 provider. This bound is
/// deliberately expressed against the direct 53.1 dependency.
pub fn assert_published_provider_is_df53<T: datafusion53::catalog::TableProvider>() {}

pub fn assert_delta_table_provider_contract() {
    assert_published_provider_is_df53::<deltalake::delta_datafusion::DeltaScanNext>();
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::{StreamExt, TryStreamExt, stream};
    use object_store::ObjectStoreExt;
    use object_store::memory::InMemory;

    #[tokio::test]
    async fn builder_uses_a_caller_owned_read_only_store() {
        let seed = Arc::new(InMemory::new());
        let log = Path::from("_delta_log/00000000000000000000.json");
        let commit = concat!(
            r#"{"protocol":{"minReaderVersion":1,"minWriterVersion":2}}"#,
            "\n",
            r#"{"metaData":{"id":"00000000-0000-0000-0000-000000000001","format":{"provider":"parquet","options":{}},"schemaString":"{\"type\":\"struct\",\"fields\":[]}","partitionColumns":[],"configuration":{},"createdTime":0}}"#,
            "\n"
        );
        seed.put(&log, commit.into()).await.unwrap();

        let read_only: Arc<dyn ObjectStore> =
            Arc::new(ReadOnlyObjectStore::new(seed as Arc<dyn ObjectStore>));
        let location = Url::parse("memory:///").unwrap();
        let table = deltalake::DeltaTableBuilder::from_url(location.clone())
            .unwrap()
            .with_storage_backend(Arc::clone(&read_only), location)
            .with_version(0)
            .load()
            .await
            .unwrap();

        assert_eq!(table.version(), Some(0));
        let provider = build_df53_provider(&table).await.unwrap();
        assert!(
            provider
                .as_any()
                .is::<deltalake::delta_datafusion::DeltaScanNext>()
        );
        let objects = table
            .object_store()
            .list(None)
            .try_collect::<Vec<_>>()
            .await
            .unwrap();
        assert_eq!(objects.len(), 1);

        let write_error = table
            .object_store()
            .put(&Path::from("forbidden"), "no".into())
            .await
            .unwrap_err();
        assert!(write_error.to_string().contains("put"));

        let delete_results = table
            .object_store()
            .delete_stream(Box::pin(stream::iter([Ok(Path::from("forbidden"))])))
            .collect::<Vec<_>>()
            .await;
        assert_eq!(delete_results.len(), 1);
        assert!(
            delete_results[0]
                .as_ref()
                .unwrap_err()
                .to_string()
                .contains("delete")
        );
    }

    #[test]
    fn published_provider_contract_is_datafusion_53() {
        assert_delta_table_provider_contract();

        // Separate major-version trait objects have separate Rust identities.
        // A `DeltaTable` satisfying the DF53 bound above cannot be handed to
        // Prisena's DF54 `register_table` seam without an upstream migration.
        assert_ne!(
            std::any::TypeId::of::<Arc<dyn datafusion53::catalog::TableProvider>>(),
            std::any::TypeId::of::<Arc<dyn datafusion54::catalog::TableProvider>>()
        );
    }
}
