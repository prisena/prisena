//! Same-capture column storage, paid before construction rather than lazily
//! borrowing an expired Open when a retained Schema page is visited later.
use super::{
    CaptureAllocations, CaptureFundingError, ParquetCaptureFunding, Result, VectorAllocation,
};
use crate::{ColumnChunk, LeafColumnStorage, LeafLevels};
use datafusion::parquet::file::metadata::ParquetMetaData;
use std::alloc::Layout;
use std::fmt;

#[derive(Default)]
struct Tracker {
    codecs: VectorAllocation,
    encodings: VectorAllocation,
}
struct WorkingTrackers<L> {
    values: Vec<Tracker>,
    _loan: L,
}

pub(super) fn capture<C: ParquetCaptureFunding>(
    metadata: &ParquetMetaData,
    groups: &[Vec<ColumnChunk>],
    funding: &C,
    journal: &mut CaptureAllocations<'_, C>,
) -> Result<Vec<LeafColumnStorage>, C> {
    funding.check_live().map_err(CaptureFundingError::Owner)?;
    let columns = metadata.file_metadata().schema_descr().columns();
    if columns.is_empty() {
        return journal.vec(0);
    }
    let loan = funding
        .reserve_working(
            Layout::array::<Tracker>(columns.len()).map_err(|_| CaptureFundingError::Layout)?,
        )
        .map_err(CaptureFundingError::Owner)?;
    let mut values = Vec::new();
    values
        .try_reserve_exact(columns.len())
        .map_err(|_| CaptureFundingError::Allocation)?;
    values.resize_with(columns.len(), Tracker::default);
    let mut trackers = WorkingTrackers {
        values,
        _loan: loan,
    };
    let mut output = journal.vec(columns.len())?;
    for (ordinal, column) in columns.iter().enumerate() {
        output.push(LeafColumnStorage {
            ordinal,
            path: journal.formatted(format_args!("{}", Path(column.path().parts())))?,
            levels: LeafLevels {
                max_definition_level: column.max_def_level(),
                max_repetition_level: column.max_rep_level(),
            },
            chunks: 0,
            compressed_bytes: 0,
            uncompressed_bytes: 0,
            values: 0,
            null_count: Some(0),
            null_count_chunks: 0,
            min_max_chunks: 0,
            codecs: Vec::new(),
            encodings: Vec::new(),
            column_index_chunks: 0,
            offset_index_chunks: 0,
            bloom_filter_chunks: 0,
        });
    }
    for chunk in groups.iter().flatten() {
        funding.check_live().map_err(CaptureFundingError::Owner)?;
        let Some(leaf) = output.get_mut(chunk.ordinal) else {
            continue;
        };
        let tracker = &mut trackers.values[chunk.ordinal];
        leaf.chunks += 1;
        leaf.compressed_bytes = leaf.compressed_bytes.saturating_add(chunk.compressed_bytes);
        leaf.uncompressed_bytes = leaf
            .uncompressed_bytes
            .saturating_add(chunk.uncompressed_bytes);
        leaf.values = leaf.values.saturating_add(chunk.values);
        leaf.null_count = match (leaf.null_count, chunk.null_count) {
            (Some(sum), Some(nulls)) => {
                leaf.null_count_chunks += 1;
                Some(sum.saturating_add(nulls))
            }
            (None, Some(_)) => {
                leaf.null_count_chunks += 1;
                None
            }
            (_, None) => None,
        };
        leaf.min_max_chunks += usize::from(!chunk.min.is_empty() && !chunk.max.is_empty());
        if !leaf.codecs.contains(&chunk.codec) {
            let codec = journal.string(&chunk.codec)?;
            journal.push(&mut leaf.codecs, &mut tracker.codecs, codec)?;
        }
        for encoding in &chunk.encodings {
            if !leaf.encodings.contains(encoding) {
                let encoding = journal.string(encoding)?;
                journal.push(&mut leaf.encodings, &mut tracker.encodings, encoding)?;
            }
        }
        leaf.column_index_chunks += usize::from(chunk.column_index != "NotPresent");
        leaf.offset_index_chunks += usize::from(chunk.offset_index != "NotPresent");
        leaf.bloom_filter_chunks += usize::from(chunk.bloom_filter != "NotPresent");
    }
    // Actual tracker Vec storage frees before its original temporary loan.
    drop(trackers);
    Ok(output)
}
struct Path<'a>(&'a [String]);
impl fmt::Display for Path<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, part) in self.0.iter().enumerate() {
            if index != 0 {
                out.write_str(".")?;
            }
            out.write_str(part)?;
        }
        Ok(())
    }
}
