//! A caller-filled, read-only inventory used only by this excluded probe.
//!
//! This storage has no filesystem, network, catalog or credential fallback.
//! Serialization drops its authority and deserialization creates an empty map.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use async_trait::async_trait;
use bytes::Bytes;
use futures::stream::BoxStream;
use iceberg::io::{
    FileIO, FileIOBuilder, FileMetadata, FileRead, FileWrite, InputFile, OutputFile, Storage,
    StorageConfig, StorageFactory,
};
use iceberg::{Error, ErrorKind};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default)]
struct State {
    entries: BTreeMap<String, Bytes>,
    reads: AtomicU64,
    denied_reads: AtomicU64,
    denied_mutations: AtomicU64,
    #[cfg(test)]
    classified_reads: std::sync::Mutex<Vec<(iceberg::io::ReadPurpose, Range<u64>)>>,
}

/// Explicit caller-owned bytes; no source path is ever opened by this module.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FrozenInventory {
    #[serde(skip)]
    state: Arc<State>,
}

impl FrozenInventory {
    pub fn new(entries: BTreeMap<String, Bytes>) -> Self {
        Self {
            state: Arc::new(State {
                entries,
                ..State::default()
            }),
        }
    }

    /// Trusted fixture access for differential source-routing tests only.
    #[cfg(test)]
    pub(crate) fn fixture_entries(&self) -> &BTreeMap<String, Bytes> {
        &self.state.entries
    }

    /// The checked-route oracle exposes only data/deletes, never raw metadata.
    #[cfg(test)]
    pub(crate) fn data_only(&self) -> Self {
        Self::new(
            self.state
                .entries
                .iter()
                .filter(|(path, _)| !path.ends_with(".avro"))
                .map(|(path, bytes)| (path.clone(), bytes.clone()))
                .collect(),
        )
    }

    pub fn file_io(&self) -> FileIO {
        FileIOBuilder::new(Arc::new(self.clone())).build()
    }

    #[cfg(test)]
    pub(crate) fn fixture_classified_reads(&self) -> Vec<(iceberg::io::ReadPurpose, Range<u64>)> {
        self.state.classified_reads.lock().unwrap().clone()
    }

    pub fn reads(&self) -> u64 {
        self.state.reads.load(Ordering::Relaxed)
    }

    pub fn denied_reads(&self) -> u64 {
        self.state.denied_reads.load(Ordering::Relaxed)
    }

    pub fn denied_mutations(&self) -> u64 {
        self.state.denied_mutations.load(Ordering::Relaxed)
    }

    fn resolve(&self, path: &str) -> iceberg::Result<Bytes> {
        self.state.entries.get(path).cloned().ok_or_else(|| {
            self.state.denied_reads.fetch_add(1, Ordering::Relaxed);
            error("read outside the caller's frozen inventory")
        })
    }

    fn deny_mutation(&self) -> Error {
        self.state.denied_mutations.fetch_add(1, Ordering::Relaxed);
        error("mutation denied by the caller's read-only inventory")
    }
}

#[typetag::serde(name = "prisena-iceberg-plugin-probe-inventory-factory")]
impl StorageFactory for FrozenInventory {
    fn build(&self, _config: &StorageConfig) -> iceberg::Result<Arc<dyn Storage>> {
        Ok(Arc::new(self.clone()))
    }
}

#[async_trait]
#[typetag::serde(name = "prisena-iceberg-plugin-probe-inventory")]
impl Storage for FrozenInventory {
    async fn exists(&self, path: &str) -> iceberg::Result<bool> {
        self.resolve(path)?;
        Ok(true)
    }

    async fn metadata(&self, path: &str) -> iceberg::Result<FileMetadata> {
        Ok(FileMetadata {
            size: self.resolve(path)?.len() as u64,
        })
    }

    async fn read(&self, path: &str) -> iceberg::Result<Bytes> {
        let bytes = self.resolve(path)?;
        self.state.reads.fetch_add(1, Ordering::Relaxed);
        Ok(bytes)
    }

    async fn reader(&self, path: &str) -> iceberg::Result<Box<dyn FileRead>> {
        Ok(Box::new(FrozenReader {
            bytes: self.resolve(path)?,
            state: Arc::clone(&self.state),
        }))
    }

    async fn write(&self, _path: &str, _bytes: Bytes) -> iceberg::Result<()> {
        Err(self.deny_mutation())
    }

    async fn writer(&self, _path: &str) -> iceberg::Result<Box<dyn FileWrite>> {
        Err(self.deny_mutation())
    }

    async fn delete(&self, _path: &str) -> iceberg::Result<()> {
        Err(self.deny_mutation())
    }

    async fn delete_prefix(&self, _path: &str) -> iceberg::Result<()> {
        Err(self.deny_mutation())
    }

    async fn delete_stream(&self, _paths: BoxStream<'static, String>) -> iceberg::Result<()> {
        Err(self.deny_mutation())
    }

    fn new_input(&self, path: &str) -> iceberg::Result<InputFile> {
        self.resolve(path)?;
        Ok(InputFile::new(Arc::new(self.clone()), path.to_owned()))
    }

    fn new_output(&self, _path: &str) -> iceberg::Result<OutputFile> {
        Err(self.deny_mutation())
    }
}

struct FrozenReader {
    bytes: Bytes,
    state: Arc<State>,
}

#[async_trait]
impl FileRead for FrozenReader {
    async fn read_classified(
        &self,
        range: Range<u64>,
        purpose: iceberg::io::ReadPurpose,
    ) -> iceberg::Result<Bytes> {
        #[cfg(test)]
        self.state
            .classified_reads
            .lock()
            .unwrap()
            .push((purpose, range.clone()));
        #[cfg(not(test))]
        let _ = purpose;
        self.read(range).await
    }

    async fn read(&self, range: Range<u64>) -> iceberg::Result<Bytes> {
        let start = usize::try_from(range.start).map_err(|_| error("range start overflow"))?;
        let end = usize::try_from(range.end).map_err(|_| error("range end overflow"))?;
        if start > end || end > self.bytes.len() {
            return Err(error("read range exceeds the frozen extent"));
        }
        self.state.reads.fetch_add(1, Ordering::Relaxed);
        Ok(self.bytes.slice(start..end))
    }
}

fn error(message: &'static str) -> Error {
    Error::new(ErrorKind::DataInvalid, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn caller_inventory_denies_unknown_reads_all_mutations_and_authority_serialization() {
        let inventory = FrozenInventory::new(BTreeMap::from([(
            "fixture://selected".into(),
            Bytes::from_static(b"abc"),
        )]));
        assert_eq!(inventory.read("fixture://selected").await.unwrap(), "abc");
        assert!(inventory.new_input("file:///etc/passwd").is_err());
        assert!(inventory.read("fixture://unselected").await.is_err());
        assert!(inventory.exists("fixture://unselected").await.is_err());
        assert!(inventory.metadata("fixture://unselected").await.is_err());
        assert!(inventory.reader("fixture://unselected").await.is_err());
        assert!(
            inventory
                .write("fixture://selected", Bytes::new())
                .await
                .is_err()
        );
        assert!(inventory.writer("fixture://selected").await.is_err());
        assert!(inventory.delete("fixture://selected").await.is_err());
        assert!(inventory.delete_prefix("fixture://").await.is_err());
        assert!(
            inventory
                .delete_stream(Box::pin(futures::stream::empty()))
                .await
                .is_err()
        );
        assert!(inventory.new_output("fixture://selected").is_err());
        assert_eq!(inventory.denied_mutations(), 6);
        assert_eq!(inventory.denied_reads(), 5);
        let reader = inventory.reader("fixture://selected").await.unwrap();
        assert_eq!(reader.read(1..3).await.unwrap(), "bc");
        assert!(reader.read(1..4).await.is_err());
        assert!(reader.read(Range { start: 3, end: 2 }).await.is_err());
        let decoded: FrozenInventory =
            serde_json::from_slice(&serde_json::to_vec(&inventory).unwrap()).unwrap();
        assert!(decoded.read("fixture://selected").await.is_err());
        let file_io = inventory.file_io();
        let decoded_io = FileIO::deserialize_all(&file_io.serialize_all().unwrap()).unwrap();
        assert!(decoded_io.new_input("fixture://selected").is_err());
    }
}
