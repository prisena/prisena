//! Named Row Group/Column Chunk arena allocations under the original account.
//! This does not parse a footer or admit its materializer/source. The caller
//! supplies the already qualified metadata and keeps this same journal through
//! complete Page capture and the final covered Subject/Session ownership.
use super::{CaptureAllocations, ParquetCaptureFunding, Result};
use crate::{
    ColumnChunk, RowGroup, SortingKey, coverage, nonnegative, parquet_logical_family,
    parquet_physical_family,
};
use datafusion::parquet::basic::{ConvertedType, LogicalType, TimeUnit};
use datafusion::parquet::file::metadata::{ColumnChunkMetaData, ParquetMetaData, RowGroupMetaData};
use datafusion::parquet::file::statistics::{Statistics, ValueStatistics};
use std::fmt::{self, Write};

pub(super) fn capture_summaries<C: ParquetCaptureFunding>(
    metadata: &ParquetMetaData,
    journal: &mut CaptureAllocations<'_, C>,
) -> Result<(Vec<RowGroup>, Vec<Vec<ColumnChunk>>), C> {
    let mut rows = journal.vec(metadata.num_row_groups())?;
    let mut columns = journal.vec(metadata.num_row_groups())?;
    for (ordinal, group) in metadata.row_groups().iter().enumerate() {
        rows.push(row_group(ordinal, group, journal)?);
        let mut chunks = journal.vec(group.num_columns())?;
        for (column, chunk) in group.columns().iter().enumerate() {
            let loaded = metadata
                .offset_index()
                .and_then(|groups| groups.get(ordinal))
                .and_then(|columns| columns.get(column))
                .is_some();
            chunks.push(column_chunk(ordinal, column, chunk, loaded, journal)?);
        }
        columns.push(chunks);
    }
    Ok((rows, columns))
}
fn row_group<C: ParquetCaptureFunding>(
    ordinal: usize,
    group: &RowGroupMetaData,
    journal: &mut CaptureAllocations<'_, C>,
) -> Result<RowGroup, C> {
    let columns = group.columns();
    let indexed = columns
        .iter()
        .filter(|c| c.column_index_offset().is_some() && c.offset_index_offset().is_some())
        .count();
    let bloom = columns
        .iter()
        .filter(|c| c.bloom_filter_offset().is_some())
        .count();
    let inferred = columns
        .iter()
        .filter_map(|c| {
            c.dictionary_page_offset()
                .unwrap_or_else(|| c.data_page_offset())
                .try_into()
                .ok()
        })
        .min()
        .unwrap_or(0);
    let sorting = if let Some(sorting) = group.sorting_columns() {
        let mut out = journal.vec(sorting.len())?;
        for sort in sorting {
            let column = match usize::try_from(sort.column_idx)
                .ok()
                .and_then(|i| columns.get(i))
            {
                Some(column) => journal
                    .formatted(format_args!("{}", PathLabel(column.column_path().parts())))?,
                None => journal.formatted(format_args!("column#{}", sort.column_idx))?,
            };
            out.push(SortingKey {
                column,
                descending: sort.descending,
                nulls_first: sort.nulls_first,
            });
        }
        Some(out)
    } else {
        None
    };
    Ok(RowGroup {
        ordinal,
        rows: nonnegative(group.num_rows()),
        columns: columns.len(),
        compressed_bytes: nonnegative(group.compressed_size()),
        uncompressed_bytes: nonnegative(group.total_byte_size()),
        offset: group
            .file_offset()
            .and_then(|v| u64::try_from(v).ok())
            .unwrap_or(inferred),
        total_byte_size: nonnegative(group.total_byte_size()),
        index_coverage: coverage(indexed, columns.len()),
        bloom_coverage: coverage(bloom, columns.len()),
        sorting,
    })
}
fn column_chunk<C: ParquetCaptureFunding>(
    row_group: usize,
    ordinal: usize,
    column: &ColumnChunkMetaData,
    loaded: bool,
    journal: &mut CaptureAllocations<'_, C>,
) -> Result<ColumnChunk, C> {
    let descriptor = column.column_descr();
    let (min, max) = match column.statistics() {
        Some(stats) => statistics(stats, journal)?,
        None => (String::new(), String::new()),
    };
    let logical_type = if let Some(logical) = descriptor.logical_type_ref() {
        journal.formatted(format_args!("{}", LogicalLabel(logical)))?
    } else if descriptor.converted_type() != ConvertedType::NONE {
        journal.formatted(format_args!("{:?}", descriptor.converted_type()))?
    } else {
        journal.formatted(format_args!("{:?}", descriptor.physical_type()))?
    };
    let mut encodings = journal.vec(column.encodings().count())?;
    for encoding in column.encodings() {
        encodings.push(journal.formatted(format_args!("{encoding:?}"))?);
    }
    Ok(ColumnChunk {
        row_group,
        ordinal,
        path: journal.formatted(format_args!("{}", PathLabel(column.column_path().parts())))?,
        physical_type: journal.formatted(format_args!("{:?}", column.column_type()))?,
        physical_type_family: parquet_physical_family(column.column_type()),
        logical_type,
        logical_type_family: parquet_logical_family(
            descriptor.logical_type_ref(),
            descriptor.converted_type(),
            Some(descriptor.physical_type()),
        ),
        codec: journal.formatted(format_args!("{:?}", column.compression_codec()))?,
        encodings,
        values: nonnegative(column.num_values()),
        null_count: column.statistics().and_then(Statistics::null_count_opt),
        compressed_bytes: nonnegative(column.compressed_size()),
        uncompressed_bytes: nonnegative(column.uncompressed_size()),
        data_offset: column.data_page_offset(),
        min,
        max,
        column_index: crate::declared_availability(column.column_index_offset().is_some()),
        offset_index: crate::index_availability(column.offset_index_offset().is_some(), loaded),
        bloom_filter: crate::declared_availability(column.bloom_filter_offset().is_some()),
    })
}
fn statistics<C: ParquetCaptureFunding>(
    stats: &Statistics,
    journal: &mut CaptureAllocations<'_, C>,
) -> Result<(String, String), C> {
    match stats {
        Statistics::Boolean(v) => values(v, journal),
        Statistics::Int32(v) => values(v, journal),
        Statistics::Int64(v) => values(v, journal),
        Statistics::Int96(v) => values(v, journal),
        Statistics::Float(v) => values(v, journal),
        Statistics::Double(v) => values(v, journal),
        Statistics::ByteArray(v) => values(v, journal),
        Statistics::FixedLenByteArray(v) => values(v, journal),
    }
}
fn values<T: fmt::Debug, C: ParquetCaptureFunding>(
    values: &ValueStatistics<T>,
    journal: &mut CaptureAllocations<'_, C>,
) -> Result<(String, String), C> {
    let min = match values.min_opt() {
        Some(value) => truncate(journal.formatted(format_args!("{value:?}"))?, journal)?,
        None => String::new(),
    };
    let max = match values.max_opt() {
        Some(value) => truncate(journal.formatted(format_args!("{value:?}"))?, journal)?,
        None => String::new(),
    };
    Ok((min, max))
}
fn truncate<C: ParquetCaptureFunding>(
    value: String,
    journal: &mut CaptureAllocations<'_, C>,
) -> Result<String, C> {
    let Some((end, _)) = value.char_indices().nth(256) else {
        return Ok(value);
    };
    journal.formatted(format_args!("{}…", &value[..end]))
}
struct PathLabel<'a>(&'a [String]);
impl fmt::Display for PathLabel<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, part) in self.0.iter().enumerate() {
            if i > 0 {
                out.write_char('.')?;
            }
            out.write_str(part)?;
        }
        Ok(())
    }
}
// This borrowed formatter has the existing schema printer's exact spelling.
// It allocates no temporary label before the journal admits its output extent.
pub(super) struct LogicalLabel<'a>(pub(super) &'a LogicalType);
impl fmt::Display for LogicalLabel<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn unit(value: &TimeUnit) -> &'static str {
            match value {
                TimeUnit::MILLIS => "MILLIS",
                TimeUnit::MICROS => "MICROS",
                TimeUnit::NANOS => "NANOS",
            }
        }
        match self.0 {
            LogicalType::Integer(v) => write!(out, "INTEGER({},{})", v.bit_width, v.is_signed),
            LogicalType::Decimal(v) => write!(out, "DECIMAL({},{})", v.precision, v.scale),
            LogicalType::Timestamp(v) => write!(
                out,
                "TIMESTAMP({},{})",
                unit(&v.unit),
                v.is_adjusted_to_u_t_c
            ),
            LogicalType::Time(v) => {
                write!(out, "TIME({},{})", unit(&v.unit), v.is_adjusted_to_u_t_c)
            }
            LogicalType::Date => out.write_str("DATE"),
            LogicalType::Bson => out.write_str("BSON"),
            LogicalType::Json => out.write_str("JSON"),
            LogicalType::String => out.write_str("STRING"),
            LogicalType::Uuid => out.write_str("UUID"),
            LogicalType::Enum => out.write_str("ENUM"),
            LogicalType::List => out.write_str("LIST"),
            LogicalType::Map => out.write_str("MAP"),
            LogicalType::Float16 => out.write_str("FLOAT16"),
            LogicalType::Variant(v) => match v.specification_version {
                Some(v) => write!(out, "VARIANT({v})"),
                None => out.write_str("VARIANT"),
            },
            LogicalType::Geometry(v) => match &v.crs {
                Some(v) => write!(out, "GEOMETRY({v})"),
                None => out.write_str("GEOMETRY"),
            },
            LogicalType::Geography(v) => match &v.crs {
                Some(crs) => write!(
                    out,
                    "GEOGRAPHY({}, {crs})",
                    v.algorithm().unwrap_or_default()
                ),
                None => write!(out, "GEOGRAPHY({})", v.algorithm().unwrap_or_default()),
            },
            LogicalType::Unknown => out.write_str("UNKNOWN"),
            LogicalType::_Unknown { field_id } => write!(out, "UNKNOWN({field_id})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datafusion::parquet::basic::{GeometryType, IntType, TimestampType, VariantType};
    #[test]
    fn borrowed_logical_labels_keep_the_existing_exact_source_spelling() {
        for logical in [
            LogicalType::Date,
            LogicalType::Json,
            LogicalType::String,
            LogicalType::Unknown,
            LogicalType::Integer(IntType {
                bit_width: 16,
                is_signed: true,
            }),
            LogicalType::Timestamp(TimestampType {
                is_adjusted_to_u_t_c: true,
                unit: TimeUnit::MICROS,
            }),
            LogicalType::Variant(VariantType {
                specification_version: Some(1),
            }),
            LogicalType::Geometry(GeometryType {
                crs: Some("EPSG:4326 / 中文".into()),
            }),
        ] {
            assert_eq!(
                LogicalLabel(&logical).to_string(),
                crate::logical_type_label(&logical)
            );
        }
    }
}
