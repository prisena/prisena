//! Explicit, checked entry point for decoding untrusted ORC sources.
//!
//! Metadata protobuf bytes must be preflighted before the caller materializes
//! the messages passed to `CheckedMetadata`. No legacy metadata reader,
//! decompressor, predicate/index reader or path reopening enters this path.

mod compression;
mod metadata;
mod resources;

use std::{collections::HashMap, io, sync::Arc};

use crate::{
    array_decoder::NaiveStripeDecoder,
    error::{OrcError, OutOfSpecSnafu, Result},
    proto,
    reader::ChunkReader,
    schema::RootDataType,
    stripe::Stripe,
};
use arrow::{
    datatypes::SchemaRef,
    record_batch::{RecordBatch, RecordBatchReader},
};
use bytes::Bytes;
use snafu::IntoError;

pub use metadata::CheckedMetadata;
pub(crate) use resources::{
    charge_array, charge_bytes, checked_lengths, checkpoint, date_calendar, dictionary_entries,
    expanded_dictionary,
};

/// A caller's cancellation and source-revision checkpoint. Any error stops
/// the iterator permanently; no later stripe or record is attempted.
pub type Checkpoint = Arc<dyn Fn() -> io::Result<()> + Send + Sync>;

#[derive(Clone, Debug)]
pub struct ReaderLimits {
    pub batch_rows: usize,
    pub max_stored_stream_bytes: usize,
    pub max_decoded_stream_bytes: usize,
    pub max_stored_stripe_bytes: usize,
    pub max_decoded_stripe_bytes: usize,
    pub max_batch_values: usize,
    pub max_batch_bytes: usize,
    pub max_value_bytes: usize,
    pub max_dictionary_entries: usize,
    pub max_dictionary_bytes: usize,
    pub max_dictionary_retained_bytes: usize,
    pub max_types: usize,
    pub max_depth: usize,
    pub max_stripes: usize,
    pub max_streams: usize,
    pub max_metadata_bytes: usize,
}

impl Default for ReaderLimits {
    fn default() -> Self {
        Self {
            batch_rows: 1024,
            max_stored_stream_bytes: 32 * 1024 * 1024,
            max_decoded_stream_bytes: 64 * 1024 * 1024,
            max_stored_stripe_bytes: 128 * 1024 * 1024,
            max_decoded_stripe_bytes: 128 * 1024 * 1024,
            max_batch_values: 262_144,
            max_batch_bytes: 64 * 1024 * 1024,
            max_value_bytes: 1024 * 1024,
            max_dictionary_entries: 65_536,
            max_dictionary_bytes: 16 * 1024 * 1024,
            max_dictionary_retained_bytes: 64 * 1024 * 1024,
            max_types: 4096,
            max_depth: 32,
            max_stripes: 16_384,
            max_streams: 262_144,
            max_metadata_bytes: 64 * 1024 * 1024,
        }
    }
}

impl ReaderLimits {
    /// Conservative scan reservation, excluding the caller's already-retained
    /// metadata/source hold and batches the engine has consumed. Covers one
    /// stored Stripe allowance plus its current source buffer, two decoded
    /// Stripe capacities during growth, schema copies, persistent decoders,
    /// two output batches (queued and in progress), directory slots and the
    /// codec's8 MiB window plus8 MiB scratch. This is not process RSS.
    pub fn working_bytes_upper_bound(&self) -> Result<usize> {
        self.validate()?;
        let mut total = 16usize * 1024 * 1024;
        for (bytes, factor) in [
            (self.max_stored_stripe_bytes, 1),
            (self.max_stored_stream_bytes, 1),
            (self.max_decoded_stripe_bytes, 2),
            (self.max_metadata_bytes, 2),
            (self.max_dictionary_retained_bytes, 1),
            (self.max_batch_bytes, 2),
            (self.max_streams, 128),
        ] {
            total = bytes
                .checked_mul(factor)
                .and_then(|bytes| total.checked_add(bytes))
                .ok_or_else(|| {
                    OutOfSpecSnafu {
                        msg: "ORC working reservation overflows this platform",
                    }
                    .build()
                })?;
        }
        Ok(total)
    }

    pub fn validate(&self) -> Result<()> {
        if self.batch_rows == 0
            || self.batch_rows > 8192
            || self.max_batch_values < self.batch_rows
            || self.max_batch_values > 1_000_000
            || self.max_types == 0
            || self.max_types > 4096
            || self.max_depth == 0
            || self.max_depth > 32
            || self.max_stripes == 0
            || self.max_stripes > 100_000
            || self.max_streams == 0
            || self.max_streams > 1_000_000
            || self.max_dictionary_entries == 0
            || self.max_dictionary_entries > 1_000_000
            || [
                self.max_stored_stream_bytes,
                self.max_decoded_stream_bytes,
                self.max_stored_stripe_bytes,
                self.max_decoded_stripe_bytes,
                self.max_batch_bytes,
                self.max_value_bytes,
                self.max_dictionary_bytes,
                self.max_dictionary_retained_bytes,
                self.max_metadata_bytes,
            ]
            .into_iter()
            .any(|size| size == 0 || size > 512 * 1024 * 1024)
        {
            return fail("Invalid bounded ORC reader limits");
        }
        Ok(())
    }
}

pub(crate) fn fail<T>(message: impl Into<String>) -> Result<T> {
    OutOfSpecSnafu {
        msg: message.into(),
    }
    .fail()
}

pub(super) fn allocate(length: usize) -> std::result::Result<Vec<u8>, String> {
    let mut result = Vec::new();
    result
        .try_reserve_exact(length)
        .map_err(|_| "Cannot reserve bounded ORC decoder storage")?;
    result.resize(length, 0);
    Ok(result)
}

pub struct BoundedArrowReader<R> {
    source: R,
    metadata: Arc<CheckedMetadata>,
    root: RootDataType,
    schema: SchemaRef,
    limits: ReaderLimits,
    checkpoint: Checkpoint,
    stripe_index: usize,
    current: Option<NaiveStripeDecoder>,
    stopped: bool,
}

impl<R: ChunkReader> BoundedArrowReader<R> {
    pub fn try_new(
        source: R,
        metadata: Arc<CheckedMetadata>,
        limits: ReaderLimits,
        checkpoint: Checkpoint,
    ) -> Result<Self> {
        limits.validate()?;
        metadata.validate_limits(&limits)?;
        checkpoint().map_err(io_error)?;
        if source.len() != metadata.file_size {
            return fail("ORC source length disagrees with checked metadata");
        }
        let root = RootDataType::from_proto(&metadata.footer.types)?;
        let schema = Arc::new(root.create_arrow_schema(&HashMap::new()));
        Ok(Self {
            source,
            metadata,
            root,
            schema,
            limits,
            checkpoint,
            stripe_index: 0,
            current: None,
            stopped: false,
        })
    }

    pub fn schema(&self) -> SchemaRef {
        self.schema.clone()
    }
    pub fn total_row_count(&self) -> u64 {
        self.metadata.footer.number_of_rows()
    }

    fn read_stream(&self, offset: u64, length: usize) -> Result<Vec<u8>> {
        let mut output = allocate(length).map_err(|msg| OutOfSpecSnafu { msg }.build())?;
        for (index, destination) in output.chunks_mut(64 * 1024).enumerate() {
            (self.checkpoint)().map_err(io_error)?;
            let position = offset
                .checked_add((index * 64 * 1024) as u64)
                .ok_or_else(|| {
                    OutOfSpecSnafu {
                        msg: "ORC stream position overflows",
                    }
                    .build()
                })?;
            let bytes = self
                .source
                .get_bytes(position, destination.len() as u64)
                .map_err(io_error)?;
            if bytes.len() != destination.len() {
                return fail("ORC source returned a short stream extent");
            }
            destination.copy_from_slice(&bytes);
        }
        Ok(output)
    }

    fn advance_stripe(&mut self) -> Result<bool> {
        let Some(info) = self.metadata.footer.stripes.get(self.stripe_index) else {
            return Ok(false);
        };
        let footer = self.metadata.stripe_footers[self.stripe_index].clone();
        self.stripe_index += 1;
        let mut streams = HashMap::new();
        let mut position = info.offset();
        let mut decoded_total = 0usize;
        for stream in &footer.streams {
            (self.checkpoint)().map_err(io_error)?;
            // The raw value, as metadata admission reads it: prost's `kind()`
            // getter maps an unknown value to the default kind.
            let kind = proto::stream::Kind::try_from(stream.kind.unwrap_or(0)).map_err(|_| {
                OutOfSpecSnafu {
                    msg: "Unknown checked ORC stream kind",
                }
                .build()
            })?;
            let length = usize::try_from(stream.length()).map_err(|_| {
                OutOfSpecSnafu {
                    msg: "ORC stream length does not fit this platform",
                }
                .build()
            })?;
            if !matches!(
                kind,
                proto::stream::Kind::RowIndex
                    | proto::stream::Kind::BloomFilter
                    | proto::stream::Kind::BloomFilterUtf8
            ) {
                let stored = self.read_stream(position, length)?;
                let remaining = self
                    .limits
                    .max_decoded_stripe_bytes
                    .checked_sub(decoded_total)
                    .ok_or_else(|| {
                        OutOfSpecSnafu {
                            msg: "ORC decoded stripe exceeds its byte limit",
                        }
                        .build()
                    })?;
                let allowance = remaining.min(self.limits.max_decoded_stream_bytes);
                let checkpoint = self.checkpoint.clone();
                let decoded = compression::decode(
                    &stored,
                    self.metadata.compression,
                    self.metadata.block_size,
                    allowance as u64,
                    &mut || checkpoint().map_err(|error| error.to_string()),
                )
                .map_err(|msg| OutOfSpecSnafu { msg }.build())?;
                // Capacity, not just initialized bytes, remains live in the
                // Stripe's Bytes. Tiny streams must not multiply an uncharged
                // codec/vector spare-capacity allowance.
                decoded_total += decoded.capacity();
                streams.insert((stream.column(), kind), Bytes::from(decoded));
            }
            position += stream.length(); // CheckedMetadata validated this sum.
        }
        charge_bytes(self.metadata.schema_work_bytes)?;
        let stripe =
            Stripe::from_checked_decoded(footer, &self.root, streams, info.number_of_rows())?;
        self.current = Some(NaiveStripeDecoder::new(
            stripe,
            self.schema.clone(),
            self.limits.batch_rows,
        )?);
        (self.checkpoint)().map_err(io_error)?;
        Ok(true)
    }
}

fn io_error(source: io::Error) -> OrcError {
    crate::error::IoSnafu.into_error(source)
}

impl<R: ChunkReader> Iterator for BoundedArrowReader<R> {
    type Item = std::result::Result<RecordBatch, arrow::error::ArrowError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.stopped {
            return None;
        }
        loop {
            let scope = resources::Scope::enter(
                self.limits.clone(),
                self.checkpoint.clone(),
                self.current.is_none(),
                self.metadata.calendar,
            );
            let result: Result<Option<RecordBatch>> = (|| {
                (self.checkpoint)().map_err(io_error)?;
                if let Some(current) = &mut self.current {
                    if let Some(batch) = current.next() {
                        let batch = batch?;
                        (self.checkpoint)().map_err(io_error)?;
                        return Ok(Some(batch));
                    }
                    self.current = None;
                    return Ok(None);
                }
                if self.advance_stripe()? {
                    Ok(None)
                } else {
                    self.stopped = true;
                    Ok(None)
                }
            })();
            drop(scope);
            match result {
                Ok(Some(batch)) => return Some(Ok(batch)),
                Ok(None) if self.stopped => return None,
                Ok(None) => {}
                Err(error) => {
                    self.stopped = true;
                    self.current = None;
                    return Some(Err(error.into()));
                }
            }
        }
    }
}

impl<R: ChunkReader> RecordBatchReader for BoundedArrowReader<R> {
    fn schema(&self) -> SchemaRef {
        self.schema.clone()
    }
}
