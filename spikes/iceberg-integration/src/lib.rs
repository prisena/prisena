use std::fmt::{Display, Formatter};
use std::sync::Arc;

use iceberg::io::FileIO;
use iceberg::spec::{FormatVersion, TableMetadata};

/// Evidence retained after opening one explicitly named metadata file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExactMetadataEvidence {
    pub metadata_location: String,
    pub table_uuid: String,
    pub current_schema_id: i32,
    pub current_snapshot_id: i64,
    pub current_manifest_list: String,
}

/// Phase-0 admission failures which must remain distinct from decoder failures.
#[derive(Debug)]
pub enum OpenError {
    Metadata(iceberg::Error),
    MissingCurrentSnapshot,
    SnapshotMismatch { expected: i64, actual: i64 },
    UnsupportedV3DeletionVectors,
}

impl Display for OpenError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Metadata(error) => write!(formatter, "failed to read Iceberg metadata: {error}"),
            Self::MissingCurrentSnapshot => write!(formatter, "metadata has no current snapshot"),
            Self::SnapshotMismatch { expected, actual } => write!(
                formatter,
                "metadata current snapshot {actual} does not match requested snapshot {expected}",
            ),
            Self::UnsupportedV3DeletionVectors => write!(
                formatter,
                "Iceberg v3 is rejected until deletion-vector admission and application are implemented",
            ),
        }
    }
}

impl std::error::Error for OpenError {}

/// Read exactly `metadata_location`, bind its exact current snapshot, and apply
/// the conservative Phase-0 format gate.
///
/// Iceberg v3 permits deletion vectors. Since this spike does not yet traverse
/// manifests and apply those vectors, it rejects all v3 metadata before any
/// snapshot can be published. Narrowing this to DV-bearing v3 tables requires
/// a complete manifest walk and is deliberately left for the implementation
/// phase.
pub async fn read_exact_metadata(
    file_io: &FileIO,
    metadata_location: &str,
    expected_snapshot_id: i64,
) -> Result<(TableMetadata, ExactMetadataEvidence), OpenError> {
    let metadata = TableMetadata::read_from(file_io, metadata_location)
        .await
        .map_err(OpenError::Metadata)?;

    if metadata.format_version() == FormatVersion::V3 {
        return Err(OpenError::UnsupportedV3DeletionVectors);
    }

    let snapshot = metadata
        .current_snapshot()
        .ok_or(OpenError::MissingCurrentSnapshot)?;
    let actual_snapshot_id = snapshot.snapshot_id();
    if actual_snapshot_id != expected_snapshot_id {
        return Err(OpenError::SnapshotMismatch {
            expected: expected_snapshot_id,
            actual: actual_snapshot_id,
        });
    }

    let evidence = ExactMetadataEvidence {
        metadata_location: metadata_location.to_owned(),
        table_uuid: metadata.uuid().to_string(),
        current_schema_id: metadata.current_schema_id(),
        current_snapshot_id: actual_snapshot_id,
        current_manifest_list: snapshot.manifest_list().to_owned(),
    };

    Ok((metadata, evidence))
}

/// Compile-time proof that the caller can provide the concrete storage factory
/// used by Iceberg's `FileIO` rather than letting Iceberg select a backend.
pub fn file_io_from_factory(factory: Arc<dyn iceberg::io::StorageFactory>) -> FileIO {
    iceberg::io::FileIOBuilder::new(factory).build()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use bytes::Bytes;
    use futures::stream::BoxStream;
    use iceberg::io::{
        FileMetadata, FileRead, FileWrite, InputFile, MemoryStorage, OutputFile, Storage,
        StorageConfig, StorageFactory,
    };
    use iceberg::{Error, ErrorKind, Result};
    use serde::{Deserialize, Serialize};

    use super::{OpenError, file_io_from_factory, read_exact_metadata};

    const V2_METADATA_LOCATION: &str = "memory://table/metadata/v2.metadata.json";
    const V3_METADATA_LOCATION: &str = "memory://table/metadata/v3.metadata.json";
    const EXPECTED_SNAPSHOT_ID: i64 = 3_055_729_675_574_597_004;

    #[derive(Clone, Debug, Default, Serialize, Deserialize)]
    struct ProbeStorage {
        inner: MemoryStorage,
        #[serde(skip, default)]
        read_paths: Arc<Mutex<Vec<String>>>,
    }

    impl ProbeStorage {
        async fn seed(&self, path: &str, bytes: &'static [u8]) {
            self.inner
                .write(path, Bytes::from_static(bytes))
                .await
                .expect("seed metadata fixture");
        }

        fn read_paths(&self) -> Vec<String> {
            self.read_paths.lock().expect("read-path lock").clone()
        }

        fn record_read(&self, path: &str) {
            self.read_paths
                .lock()
                .expect("read-path lock")
                .push(path.to_owned());
        }

        fn read_only_error() -> Error {
            Error::new(
                ErrorKind::FeatureUnsupported,
                "the injected Phase-0 storage is read-only",
            )
        }
    }

    #[async_trait]
    #[typetag::serde(name = "prisena-iceberg-phase0-probe-storage")]
    impl Storage for ProbeStorage {
        async fn exists(&self, path: &str) -> Result<bool> {
            self.inner.exists(path).await
        }

        async fn metadata(&self, path: &str) -> Result<FileMetadata> {
            self.inner.metadata(path).await
        }

        async fn read(&self, path: &str) -> Result<Bytes> {
            self.record_read(path);
            self.inner.read(path).await
        }

        async fn reader(&self, path: &str) -> Result<Box<dyn FileRead>> {
            self.record_read(path);
            self.inner.reader(path).await
        }

        async fn write(&self, _path: &str, _bytes: Bytes) -> Result<()> {
            Err(Self::read_only_error())
        }

        async fn writer(&self, _path: &str) -> Result<Box<dyn FileWrite>> {
            Err(Self::read_only_error())
        }

        async fn delete(&self, _path: &str) -> Result<()> {
            Err(Self::read_only_error())
        }

        async fn delete_prefix(&self, _path: &str) -> Result<()> {
            Err(Self::read_only_error())
        }

        async fn delete_stream(&self, _paths: BoxStream<'static, String>) -> Result<()> {
            Err(Self::read_only_error())
        }

        fn new_input(&self, path: &str) -> Result<InputFile> {
            Ok(InputFile::new(Arc::new(self.clone()), path.to_owned()))
        }

        fn new_output(&self, _path: &str) -> Result<OutputFile> {
            Err(Self::read_only_error())
        }
    }

    #[derive(Clone, Debug, Default, Serialize, Deserialize)]
    struct ProbeStorageFactory {
        storage: ProbeStorage,
        #[serde(skip, default)]
        builds: Arc<AtomicUsize>,
    }

    #[typetag::serde(name = "prisena-iceberg-phase0-probe-factory")]
    impl StorageFactory for ProbeStorageFactory {
        fn build(&self, _config: &StorageConfig) -> Result<Arc<dyn Storage>> {
            self.builds.fetch_add(1, Ordering::SeqCst);
            Ok(Arc::new(self.storage.clone()))
        }
    }

    #[tokio::test]
    async fn reads_only_the_explicit_metadata_and_binds_the_exact_snapshot() {
        let storage = ProbeStorage::default();
        storage
            .seed(
                V2_METADATA_LOCATION,
                include_bytes!("../../../test-data/iceberg/metadata-only/v2.metadata.json"),
            )
            .await;
        let builds = Arc::new(AtomicUsize::new(0));
        let factory = ProbeStorageFactory {
            storage: storage.clone(),
            builds: builds.clone(),
        };
        let file_io = file_io_from_factory(Arc::new(factory));

        let (metadata, evidence) =
            read_exact_metadata(&file_io, V2_METADATA_LOCATION, EXPECTED_SNAPSHOT_ID)
                .await
                .expect("read exact v2 metadata");

        assert_eq!(builds.load(Ordering::SeqCst), 1);
        assert_eq!(storage.read_paths(), vec![V2_METADATA_LOCATION]);
        assert_eq!(metadata.current_snapshot_id(), Some(EXPECTED_SNAPSHOT_ID));
        assert_eq!(evidence.metadata_location, V2_METADATA_LOCATION);
        assert_eq!(evidence.current_snapshot_id, EXPECTED_SNAPSHOT_ID);
        assert_eq!(evidence.current_schema_id, 1);
        assert_eq!(evidence.current_manifest_list, "s3://a/b/2.avro");
        assert_eq!(evidence.table_uuid, "9c12d441-03fe-4693-9a96-a0705ddf69c1");
    }

    #[tokio::test]
    async fn rejects_a_different_requested_snapshot_instead_of_silently_using_current() {
        let storage = ProbeStorage::default();
        storage
            .seed(
                V2_METADATA_LOCATION,
                include_bytes!("../../../test-data/iceberg/metadata-only/v2.metadata.json"),
            )
            .await;
        let file_io = file_io_from_factory(Arc::new(ProbeStorageFactory {
            storage,
            builds: Arc::new(AtomicUsize::new(0)),
        }));

        let error = read_exact_metadata(&file_io, V2_METADATA_LOCATION, 7)
            .await
            .expect_err("snapshot mismatch must reject");

        assert!(matches!(
            error,
            OpenError::SnapshotMismatch {
                expected: 7,
                actual: EXPECTED_SNAPSHOT_ID,
            }
        ));
    }

    #[tokio::test]
    async fn rejects_v3_before_a_dv_capable_snapshot_can_be_published() {
        let storage = ProbeStorage::default();
        storage
            .seed(
                V3_METADATA_LOCATION,
                include_bytes!("../../../test-data/iceberg/metadata-only/v3.metadata.json"),
            )
            .await;
        let file_io = file_io_from_factory(Arc::new(ProbeStorageFactory {
            storage,
            builds: Arc::new(AtomicUsize::new(0)),
        }));

        let error = read_exact_metadata(&file_io, V3_METADATA_LOCATION, 1)
            .await
            .expect_err("v3 must fail closed in Phase 0");

        assert!(matches!(error, OpenError::UnsupportedV3DeletionVectors));
    }
}
