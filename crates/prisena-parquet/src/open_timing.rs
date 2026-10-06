//! Optional, coarse Open observations. These wrappers are used only while
//! loading the footer and optional indexes, never by Page capture or live reads.

use std::io::{Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bytes::Bytes;
use datafusion::parquet::errors::Result as ParquetResult;
use datafusion::parquet::file::reader::{ChunkReader, Length};

use crate::{ParquetRandomAccess, ParquetRangeFuture};

/// Completed portions of an Open; no source identity or data crosses this seam.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParquetOpenTimingStage {
    /// Initial descriptor revision witness and metadata reader setup.
    Source,
    /// Wall time in footer/index reader calls, including admission and waiting.
    Read,
    /// Metadata-load elapsed time minus reader-call time. Includes decoding,
    /// validation and setup; this is neither pure Thrift CPU time nor a span.
    Decode,
    /// Required structure capture, retention accounting and Overview assembly.
    Capture,
    /// A boundary marker, not a completed duration.
    CaptureBegin,
}

/// A best-effort diagnostic sink. Its failure cannot change capture results.
pub type ParquetOpenTimingObserver = dyn Fn(ParquetOpenTimingStage, Duration) + Send + Sync;

pub(crate) fn report(
    observer: Option<&ParquetOpenTimingObserver>,
    stage: ParquetOpenTimingStage,
    elapsed: Duration,
) {
    if let Some(observer) = observer {
        let _ = catch_unwind(AssertUnwindSafe(|| observer(stage, elapsed)));
    }
}

pub(crate) fn report_elapsed(
    observer: Option<&ParquetOpenTimingObserver>,
    stage: ParquetOpenTimingStage,
    started: Option<Instant>,
) {
    if let Some(started) = started {
        report(observer, stage, started.elapsed());
    }
}

pub(crate) struct MetadataTiming {
    started: Instant,
    read_nanos: AtomicU64,
}

impl MetadataTiming {
    pub(crate) fn new() -> Self {
        Self {
            started: Instant::now(),
            read_nanos: AtomicU64::new(0),
        }
    }

    fn add_read(&self, elapsed: Duration) {
        let nanos = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
        let _ = self
            .read_nanos
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |total| {
                Some(total.saturating_add(nanos))
            });
    }

    fn read<T>(&self, work: impl FnOnce() -> T) -> T {
        let started = Instant::now();
        let result = work();
        self.add_read(started.elapsed());
        result
    }

    pub(crate) fn report(&self, observer: Option<&ParquetOpenTimingObserver>) {
        let elapsed = self.started.elapsed();
        let read = Duration::from_nanos(self.read_nanos.load(Ordering::Relaxed));
        report(observer, ParquetOpenTimingStage::Read, read);
        report(
            observer,
            ParquetOpenTimingStage::Decode,
            elapsed.saturating_sub(read),
        );
    }
}

/// Delegates exactly the existing reader calls. The public Parquet loaders
/// interleave reads with decoding, so the split uses bounded metadata-scope
/// residual time instead of replacing their parser or changing read ranges.
pub(crate) struct MetadataReader<'a, Reader> {
    reader: Reader,
    timing: &'a MetadataTiming,
}

impl<'a, Reader> MetadataReader<'a, Reader> {
    pub(crate) fn new(reader: Reader, timing: &'a MetadataTiming) -> Self {
        Self { reader, timing }
    }
}

impl<Reader: Read> Read for MetadataReader<'_, Reader> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.timing.read(|| self.reader.read(buffer))
    }
}

impl<Reader: Seek> Seek for MetadataReader<'_, Reader> {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        self.timing.read(|| self.reader.seek(position))
    }
}

impl<Reader: Length> Length for MetadataReader<'_, Reader> {
    fn len(&self) -> u64 {
        self.reader.len()
    }
}

impl<'a, Reader: ChunkReader> ChunkReader for MetadataReader<'a, Reader> {
    type T = MetadataReader<'a, Reader::T>;

    fn get_read(&self, start: u64) -> ParquetResult<Self::T> {
        self.timing
            .read(|| self.reader.get_read(start))
            .map(|reader| MetadataReader::new(reader, self.timing))
    }

    fn get_bytes(&self, start: u64, length: usize) -> ParquetResult<Bytes> {
        self.timing.read(|| self.reader.get_bytes(start, length))
    }
}

pub(crate) struct MetadataRandomAccess<'a, Reader: ?Sized> {
    reader: &'a Reader,
    timing: &'a MetadataTiming,
}

impl<'a, Reader: ?Sized> MetadataRandomAccess<'a, Reader> {
    pub(crate) fn new(reader: &'a Reader, timing: &'a MetadataTiming) -> Self {
        Self { reader, timing }
    }
}

impl<Reader: ParquetRandomAccess + ?Sized> ParquetRandomAccess
    for MetadataRandomAccess<'_, Reader>
{
    fn len(&self) -> u64 {
        self.reader.len()
    }

    fn read_range(&self, range: std::ops::Range<u64>) -> ParquetRangeFuture<'_> {
        Box::pin(async move {
            let started = Instant::now();
            let result = self.reader.read_range(range).await;
            self.timing.add_read(started.elapsed());
            result
        })
    }
}
