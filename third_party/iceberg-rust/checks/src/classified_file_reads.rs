//! Real official Parquet reader call-site purposes. Trusted writer fixtures
//! exercise routing only; this is no native metadata/decoder/budget authority.
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use arrow_array::{Int64Array, RecordBatch};
use arrow_schema::{DataType, Field, Schema};
use async_trait::async_trait;
use bytes::Bytes;
use iceberg::arrow::ArrowFileReader;
use iceberg::io::{FileMetadata, FileRead, ReadPurpose};
use iceberg::{Error, ErrorKind};
use parquet::arrow::ArrowWriter;
use parquet::arrow::async_reader::AsyncFileReader;

type ReadCall = (ReadPurpose, Range<u64>);

struct Classified {
    bytes: Bytes,
    calls: Arc<Mutex<Vec<ReadCall>>>,
    unclassified: Arc<AtomicUsize>,
    fail_metadata: Arc<AtomicBool>,
    pending_metadata: Arc<AtomicBool>,
}
#[async_trait]
impl FileRead for Classified {
    async fn read(&self, _: Range<u64>) -> iceberg::Result<Bytes> {
        self.unclassified.fetch_add(1, Ordering::Relaxed);
        Err(Error::new(
            ErrorKind::DataInvalid,
            "unclassified fixture route",
        ))
    }
    async fn read_classified(
        &self,
        range: Range<u64>,
        purpose: ReadPurpose,
    ) -> iceberg::Result<Bytes> {
        self.calls.lock().unwrap().push((purpose, range.clone()));
        if purpose == ReadPurpose::Metadata && self.pending_metadata.load(Ordering::Relaxed) {
            futures::future::pending::<()>().await;
        }
        if purpose == ReadPurpose::Metadata && self.fail_metadata.load(Ordering::Relaxed) {
            return Err(Error::new(
                ErrorKind::DataInvalid,
                "imposed metadata fixture refusal",
            ));
        }
        Ok(self.bytes.slice(range.start as usize..range.end as usize))
    }
}
fn bytes() -> Bytes {
    let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, false)]));
    let batch =
        RecordBatch::try_new(schema.clone(), vec![Arc::new(Int64Array::from(vec![1, 2]))]).unwrap();
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new(&mut bytes, schema, None).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    bytes.into()
}
#[tokio::test]
async fn real_metadata_fetch_and_column_ranges_keep_explicit_purpose_through_boxed_reader() {
    let bytes = bytes();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let unclassified = Arc::new(AtomicUsize::new(0));
    let fail = Arc::new(AtomicBool::new(false));
    let source: Box<dyn FileRead> = Box::new(Classified {
        bytes: bytes.clone(),
        calls: calls.clone(),
        unclassified: unclassified.clone(),
        fail_metadata: fail.clone(),
        pending_metadata: Arc::new(AtomicBool::new(false)),
    });
    let mut reader = ArrowFileReader::new(
        FileMetadata {
            size: bytes.len() as u64,
        },
        Box::new(source),
    );
    let metadata = reader.get_metadata(None).await.unwrap();
    assert_eq!(metadata.file_metadata().num_rows(), 2);
    assert!(!calls.lock().unwrap().is_empty());
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .all(|(purpose, _)| *purpose == ReadPurpose::Metadata)
    );
    calls.lock().unwrap().clear();
    assert_eq!(reader.get_bytes(0..4).await.unwrap().as_ref(), b"PAR1");
    let ranges = reader.get_byte_ranges(vec![4..8, 8..12]).await.unwrap();
    assert_eq!(ranges, vec![bytes.slice(4..8), bytes.slice(8..12)]);
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .all(|(purpose, _)| *purpose == ReadPurpose::Data)
    );
    calls.lock().unwrap().clear();
    fail.store(true, Ordering::Relaxed);
    assert!(reader.get_metadata(None).await.is_err());
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .all(|(purpose, _)| *purpose == ReadPurpose::Metadata)
    );
    calls.lock().unwrap().clear();
    assert_eq!(reader.get_bytes(0..4).await.unwrap().as_ref(), b"PAR1");
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .all(|(purpose, _)| *purpose == ReadPurpose::Data)
    );
    assert_eq!(unclassified.load(Ordering::Relaxed), 0);
}
struct Legacy(Bytes);
#[async_trait]
impl FileRead for Legacy {
    async fn read(&self, range: Range<u64>) -> iceberg::Result<Bytes> {
        Ok(self.0.slice(range.start as usize..range.end as usize))
    }
}
#[tokio::test]
async fn default_classified_method_preserves_original_reader_bytes() {
    let legacy: Box<dyn FileRead> = Box::new(Legacy(Bytes::from_static(b"original")));
    for purpose in [ReadPurpose::Metadata, ReadPurpose::Data] {
        assert_eq!(
            legacy
                .read_classified(1..4, purpose)
                .await
                .unwrap()
                .as_ref(),
            b"rig"
        );
    }
}

#[tokio::test]
async fn dropping_pending_metadata_fetch_leaves_subsequent_data_classification_unchanged() {
    let bytes = bytes();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let unclassified = Arc::new(AtomicUsize::new(0));
    let pending = Arc::new(AtomicBool::new(true));
    let mut reader = ArrowFileReader::new(
        FileMetadata {
            size: bytes.len() as u64,
        },
        Box::new(Classified {
            bytes,
            calls: calls.clone(),
            unclassified: unclassified.clone(),
            fail_metadata: Arc::new(AtomicBool::new(false)),
            pending_metadata: pending,
        }),
    );
    {
        let future = reader.get_metadata(None);
        futures::pin_mut!(future);
        assert!(futures::poll!(future.as_mut()).is_pending());
        assert!(!calls.lock().unwrap().is_empty());
        assert!(
            calls
                .lock()
                .unwrap()
                .iter()
                .all(|(role, _)| *role == ReadPurpose::Metadata)
        );
    }
    calls.lock().unwrap().clear();
    assert_eq!(reader.get_bytes(0..4).await.unwrap().as_ref(), b"PAR1");
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .all(|(role, _)| *role == ReadPurpose::Data)
    );
    assert_eq!(unclassified.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn public_arrow_scan_counts_original_classified_metadata_and_data_requests() {
    use crate::frozen_storage::FrozenInventory;
    use futures::TryStreamExt;
    use iceberg::Runtime;
    use iceberg::arrow::ArrowReaderBuilder;
    use iceberg::scan::{FileScanTask, FileScanTaskStream};
    use iceberg::spec::{DataFileFormat, NestedField, PrimitiveType, Type};
    use std::collections::BTreeMap;

    let bytes = bytes();
    let length = bytes.len() as u64;
    let path = "fixture://classified.parquet";
    let inventory = FrozenInventory::new(BTreeMap::from([(path.to_owned(), bytes)]));
    let schema = Arc::new(
        iceberg::spec::Schema::builder()
            .with_fields(vec![Arc::new(NestedField::required(
                1,
                "id",
                Type::Primitive(PrimitiveType::Long),
            ))])
            .build()
            .unwrap(),
    );
    let task = FileScanTask::builder()
        .with_file_size_in_bytes(length)
        .with_start(0)
        .with_length(length)
        .with_data_file_path(path.to_owned())
        .with_data_file_format(DataFileFormat::Parquet)
        .with_schema(schema)
        .with_project_field_ids(vec![1])
        .with_case_sensitive(true)
        .build()
        .unwrap();
    let tasks: FileScanTaskStream = Box::pin(futures::stream::iter([Ok(task)]));
    let scan = ArrowReaderBuilder::new(inventory.file_io(), Runtime::current())
        .with_options(
            iceberg::arrow::ArrowReaderOptions::builder()
                .with_data_file_concurrency_limit(1)
                .build(),
        )
        .build()
        .read(tasks)
        .unwrap();
    let metrics = scan.metrics().clone();
    let batches: Vec<RecordBatch> = scan.stream().try_collect().await.unwrap();
    assert_eq!(batches.iter().map(RecordBatch::num_rows).sum::<usize>(), 2);
    let calls = inventory.fixture_classified_reads();
    assert!(
        calls
            .iter()
            .any(|(purpose, _)| *purpose == ReadPurpose::Metadata)
    );
    assert!(
        calls
            .iter()
            .any(|(purpose, _)| *purpose == ReadPurpose::Data)
    );
    assert_eq!(
        inventory.reads(),
        calls.len() as u64,
        "every physical request passed its explicit role through CountingFileRead"
    );
    assert_eq!(
        metrics.bytes_read(),
        calls
            .iter()
            .map(|(_, range)| range.end - range.start)
            .sum::<u64>()
    );
    assert_eq!(inventory.denied_reads(), 0);
}
