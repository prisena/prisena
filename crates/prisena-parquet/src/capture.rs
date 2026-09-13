//! Controls for local capture, independent of the composing Open lifecycle.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use bytes::Bytes;
use datafusion::parquet::errors::{ParquetError, Result as ParquetResult};
use datafusion::parquet::file::reader::{ChunkReader, Length};
use prisena_model::CommandResult;
use serde::Serialize;

/// Caller-owned control of one local Parquet capture. The caller freezes the
/// budget and owns cancellation, deadlines and aggregate source-read accounting.
/// The format owns where checkpoints and metadata reads occur.
pub trait ParquetCaptureControl: Send + Sync {
    /// Check cancellation/deadline without publishing progress.
    fn check_live(&self) -> CommandResult<()>;

    /// Report completed Row Group captures. An optional-index recapture extends
    /// the total and continues the completed count instead of resetting it.
    fn checkpoint(&self, completed_units: u64, total_units: Option<u64>) -> CommandResult<()>;

    /// Admit the requested byte count before a metadata read starts. The
    /// matching completion lets the owner release unused admission after a
    /// short or failed read. Admission must itself check cancellation/deadline;
    /// the byte-reader hot path does not separately report a checkpoint.
    fn before_metadata_read(&self, bytes: u64) -> CommandResult<()>;

    /// Complete a successfully admitted read, including a failed I/O operation
    /// (`delivered == 0`). This must remain callable after cancellation so the
    /// owner can release unused admission. The default keeps conservative
    /// requested-byte accounting for callers that do not reconcile their budget.
    fn after_metadata_read(&self, _requested: u64, _delivered: u64) -> CommandResult<()> {
        Ok(())
    }

    /// Observe a successful seek of the local capture File. This optional
    /// accounting hook does not change the reader's position or admission.
    fn metadata_seeked(&self, _position: u64) {}

    /// Frozen process retained-byte headroom observed by the owner at attempt
    /// start. This early hint is separate from the format policy and cannot
    /// replace the owner's final atomic process admission.
    fn retained_byte_limit(&self) -> Option<u64> {
        None
    }
}

pub(crate) struct UncontrolledCapture;

impl ParquetCaptureControl for UncontrolledCapture {
    fn check_live(&self) -> CommandResult<()> {
        Ok(())
    }

    fn checkpoint(&self, _completed_units: u64, _total_units: Option<u64>) -> CommandResult<()> {
        Ok(())
    }

    fn before_metadata_read(&self, _bytes: u64) -> CommandResult<()> {
        Ok(())
    }
}

pub(crate) struct CaptureReads {
    control: Arc<dyn ParquetCaptureControl>,
    delivered_bytes: AtomicU64,
    failure: OnceLock<String>,
    process_retained_limit: Option<u64>,
    completed_row_groups: AtomicU64,
    total_row_groups: AtomicU64,
}

impl CaptureReads {
    pub(crate) fn new(control: Arc<dyn ParquetCaptureControl>) -> Arc<Self> {
        let process_retained_limit = control.retained_byte_limit();
        Arc::new(Self {
            control,
            delivered_bytes: AtomicU64::new(0),
            failure: OnceLock::new(),
            process_retained_limit,
            completed_row_groups: AtomicU64::new(0),
            total_row_groups: AtomicU64::new(0),
        })
    }

    fn check_failure(&self) -> CommandResult<()> {
        if let Some(error) = self.failure.get() {
            return Err(error.clone());
        }
        Ok(())
    }

    pub(crate) fn check_live(&self) -> CommandResult<()> {
        self.check_failure()?;
        self.admit(self.control.check_live())
    }

    pub(crate) fn begin_row_group_pass(&self, groups: u64) -> CommandResult<()> {
        self.total_row_groups
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |total| {
                total.checked_add(groups)
            })
            .map_err(|_| "Parquet capture progress total overflowed".to_owned())?;
        self.report_progress()
    }

    fn complete_row_group(&self) -> CommandResult<()> {
        self.completed_row_groups
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |completed| {
                completed.checked_add(1)
            })
            .map_err(|_| "Parquet capture progress count overflowed".to_owned())?;
        self.report_progress()
    }

    fn report_progress(&self) -> CommandResult<()> {
        self.check_failure()?;
        self.admit(self.control.checkpoint(
            self.completed_row_groups.load(Ordering::Acquire),
            Some(self.total_row_groups.load(Ordering::Acquire)),
        ))
    }

    pub(crate) fn check_retained_bytes(&self, subject_limit: u64, bytes: u64) -> CommandResult<()> {
        super::enforce_limit("Parquet subject retained bytes", bytes, subject_limit)?;
        if let Some(limit) = self.process_retained_limit {
            super::enforce_limit("process retained bytes at attempt start", bytes, limit)?;
        }
        Ok(())
    }

    pub(crate) fn retention_limit_description(
        &self,
        subject_limit: u64,
        bytes: u64,
    ) -> Option<String> {
        if bytes > subject_limit {
            Some(format!(
                "this Open policy's {subject_limit}-byte per-subject retention"
            ))
        } else {
            self.process_retained_limit
                .filter(|limit| bytes > *limit)
                .map(|limit| {
                    format!("the {limit}-byte headroom for process retained bytes at attempt start")
                })
        }
    }

    fn admit(&self, result: CommandResult<()>) -> CommandResult<()> {
        if let Err(error) = &result {
            let _ = self.failure.set(error.clone());
        }
        result
    }

    fn before_read(&self, bytes: usize) -> std::io::Result<()> {
        self.check_failure().map_err(std::io::Error::other)?;
        self.admit(self.control.before_metadata_read(bytes as u64))
            .map_err(std::io::Error::other)
    }

    fn after_read(&self, requested: usize, delivered: usize) -> std::io::Result<()> {
        self.delivered_bytes
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current.checked_add(delivered as u64)
            })
            .map_err(|_| std::io::Error::other("Parquet source-read accounting overflowed"))?;
        // No checkpoint here: a concurrent cancellation must not prevent the
        // owner from returning the unread part of an admitted range.
        self.admit(
            self.control
                .after_metadata_read(requested as u64, delivered as u64),
        )
        .map_err(std::io::Error::other)
    }

    pub(crate) fn delivered_bytes(&self) -> u64 {
        self.delivered_bytes.load(Ordering::Acquire)
    }
}

/// Only the descriptor bound by Open enters this reader. Clones preserve that
/// object and every read, including dependency-owned footer/index reads, crosses
/// the same admission hook. This reader is never retained by the Subject.
pub(crate) struct CaptureFile {
    file: File,
    length: u64,
    reads: Arc<CaptureReads>,
}

impl CaptureFile {
    pub(crate) fn new(file: File, length: u64, reads: Arc<CaptureReads>) -> Self {
        Self {
            file,
            length,
            reads,
        }
    }

    pub(crate) fn try_clone(&self) -> std::io::Result<Self> {
        Ok(Self::new(
            self.file.try_clone()?,
            self.length,
            Arc::clone(&self.reads),
        ))
    }

    pub(crate) fn file(&self) -> &File {
        &self.file
    }

    pub(crate) fn delivered_bytes(&self) -> u64 {
        self.reads.delivered_bytes()
    }
}

impl Read for CaptureFile {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        self.reads.before_read(buffer.len())?;
        let result = self.file.read(buffer);
        let delivered = result.as_ref().copied().unwrap_or(0);
        self.reads.after_read(buffer.len(), delivered)?;
        result
    }
}

impl Seek for CaptureFile {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        let position = self.file.seek(position)?;
        self.reads.control.metadata_seeked(position);
        Ok(position)
    }
}

impl Length for CaptureFile {
    fn len(&self) -> u64 {
        self.length
    }
}

impl ChunkReader for CaptureFile {
    type T = Self;

    fn get_read(&self, start: u64) -> ParquetResult<Self::T> {
        let mut reader = self.try_clone()?;
        reader.seek(SeekFrom::Start(start))?;
        Ok(reader)
    }

    fn get_bytes(&self, start: u64, length: usize) -> ParquetResult<Bytes> {
        self.reads.check_live().map_err(ParquetError::General)?;
        if start
            .checked_add(length as u64)
            .is_none_or(|end| end > self.length)
        {
            return Err(ParquetError::General(
                "Parquet metadata range exceeds the opened file".to_owned(),
            ));
        }
        let mut reader = self.get_read(start)?;
        let mut buffer = Vec::new();
        buffer.try_reserve_exact(length).map_err(|error| {
            ParquetError::General(format!(
                "Could not allocate Parquet metadata range: {error}"
            ))
        })?;
        buffer.resize(length, 0);
        reader.read_exact(&mut buffer)?;
        Ok(buffer.into())
    }
}

/// A counting sink avoids allocating a serialized copy of the retained arena.
#[derive(Default)]
struct SerializedLength(u64);

impl Write for SerializedLength {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.checked_add(bytes.len() as u64).ok_or_else(|| {
            std::io::Error::other("Parquet serialized-length accounting overflowed")
        })?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub(crate) fn serialized_len(value: &impl Serialize) -> CommandResult<u64> {
    let mut sink = SerializedLength::default();
    serde_json::to_writer(&mut sink, value)
        .map_err(|error| format!("Could not measure normalized Parquet structure: {error}"))?;
    Ok(sink.0)
}

/// Early required-retention admission counts complete records before inserting
/// them. Container punctuation is included by the final independent measure;
/// this running lower bound never refuses content that the final measure admits.
pub(crate) struct RequiredRetention<'a> {
    bytes: u64,
    limit: u64,
    reads: &'a CaptureReads,
}

impl<'a> RequiredRetention<'a> {
    pub(crate) fn new(bytes: u64, limit: u64, reads: &'a CaptureReads) -> CommandResult<Self> {
        reads.check_retained_bytes(limit, bytes)?;
        Ok(Self {
            bytes,
            limit,
            reads,
        })
    }

    pub(crate) fn check_live(&self) -> CommandResult<()> {
        self.reads.check_live()
    }

    pub(crate) fn complete_row_group(&self) -> CommandResult<()> {
        self.reads.complete_row_group()
    }

    pub(crate) fn retain(&mut self, value: &impl Serialize) -> CommandResult<()> {
        self.check_live()?;
        self.bytes = super::checked_total(self.bytes, serialized_len(value)?)?;
        self.reads.check_retained_bytes(self.limit, self.bytes)
    }
}
