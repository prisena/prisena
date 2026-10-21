//! Checked row binding over the exact messages and framing admitted by Open.

use crate::OrcInspection;
use arrow_schema::SchemaRef;
use orc_rust::{
    bounded::{BoundedArrowReader, CheckedMetadata, Checkpoint, ReaderLimits},
    proto,
    reader::ChunkReader,
};
use std::{mem::size_of, sync::Arc};

#[derive(Clone, Debug)]
pub struct OrcReadCapture {
    pub inspection: OrcInspection,
    pub binding: Result<OrcReadBinding, String>,
}

impl OrcReadCapture {
    /// Owned capture capacity, with conservative cached Arrow schema storage.
    pub fn retained_bytes(&self) -> u64 {
        let mut total = size_of::<Self>() as u64 + self.inspection.retained_bytes()
            - size_of::<OrcInspection>() as u64;
        match &self.binding {
            Ok(binding) => total += binding.retained_bytes() - size_of::<OrcReadBinding>() as u64,
            Err(error) => total += error.capacity() as u64,
        }
        total
    }
}

#[derive(Clone, Debug)]
pub struct OrcReadBinding {
    metadata: Arc<CheckedMetadata>,
    schema: SchemaRef,
    limits: ReaderLimits,
}

impl OrcReadBinding {
    pub fn schema(&self) -> SchemaRef {
        self.schema.clone()
    }
    pub fn limits(&self) -> &ReaderLimits {
        &self.limits
    }
    pub fn working_bytes_upper_bound(&self) -> Result<usize, String> {
        self.limits
            .working_bytes_upper_bound()
            .map_err(|error| error.to_string())
    }
    pub fn retained_bytes(&self) -> u64 {
        size_of::<Self>() as u64
            + self.metadata.retained_bytes()
            + 2 * size_of::<usize>() as u64
            + self.metadata.schema_retained_bytes_upper_bound()
    }

    /// Fresh source-neutral reader for one Preview or Query scan. Each caller
    /// supplies the Host-descriptor ChunkReader and its own cheap checkpoint;
    /// source revision fences remain with that source and the execution guard.
    pub fn reader<R: ChunkReader>(
        &self,
        source: R,
        batch_rows: usize,
        checkpoint: Checkpoint,
    ) -> Result<BoundedArrowReader<R>, String> {
        let mut limits = self.limits.clone();
        if batch_rows == 0 {
            return Err("ORC batch row count must be positive".into());
        }
        limits.batch_rows = limits.batch_rows.min(batch_rows).min(1024);
        BoundedArrowReader::try_new(source, self.metadata.clone(), limits, checkpoint)
            .map_err(|error| error.to_string())
    }
}

pub(crate) fn bind(
    file_size: u64,
    tail_start: u64,
    postscript_length: u64,
    postscript: proto::PostScript,
    footer: proto::Footer,
    stripe_footers: Vec<proto::StripeFooter>,
) -> Result<OrcReadBinding, String> {
    let base = ReaderLimits::default();
    let metadata = Arc::new(
        CheckedMetadata::try_new_with_tail(
            file_size,
            tail_start,
            postscript_length,
            postscript,
            footer,
            stripe_footers,
            &base,
        )
        .map_err(|error| error.to_string())?,
    );
    let schema = metadata.schema().map_err(|error| error.to_string())?;
    let limits = metadata
        .reader_limits(&base)
        .map_err(|error| error.to_string())?;
    Ok(OrcReadBinding {
        metadata,
        schema,
        limits,
    })
}
