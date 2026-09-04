use super::{Context, error};
use crate::{BloomColumns, GenerationError, ParquetCompression, StatisticsLevel, dataset};
use parquet::{
    arrow::ArrowWriter,
    basic::Compression,
    file::properties::{EnabledStatistics, WriterProperties},
    schema::types::ColumnPath,
};
use std::{fs::File, path::Path};

/// Resolve the accepted format's own Parquet controls. Iceberg and Delta never
/// inherit the standalone Parquet draft, even when generated in the same job.
pub(crate) fn properties(context: &Context<'_>) -> WriterProperties {
    let options = context.parquet_options();
    let compression = match options.compression {
        ParquetCompression::None => Compression::UNCOMPRESSED,
        ParquetCompression::Snappy => Compression::SNAPPY,
        ParquetCompression::Zstd => Compression::ZSTD(Default::default()),
        ParquetCompression::Gzip => Compression::GZIP(Default::default()),
    };
    let statistics = match options.statistics {
        StatisticsLevel::None => EnabledStatistics::None,
        StatisticsLevel::Chunk => EnabledStatistics::Chunk,
        StatisticsLevel::Page => EnabledStatistics::Page,
    };
    let page_bytes = options.page_kib as usize * 1024;
    // Page limits are inspected only between native write batches. This keeps
    // their granularity useful even for deliberately small inspection pages.
    let write_batch_rows = 1024_usize
        .min(options.page_rows as usize)
        .min((page_bytes / 256).max(1));
    let mut builder = WriterProperties::builder()
        .set_compression(compression)
        .set_max_row_group_row_count(Some(options.row_group_rows as usize))
        .set_data_page_size_limit(page_bytes)
        .set_data_page_row_count_limit(options.page_rows as usize)
        .set_write_batch_size(write_batch_rows)
        .set_dictionary_enabled(options.dictionary)
        .set_statistics_enabled(statistics)
        .set_offset_index_disabled(!options.offset_index)
        .set_bloom_filter_enabled(false);
    match options.bloom_columns {
        BloomColumns::None => {}
        BloomColumns::All => {
            builder = builder
                .set_bloom_filter_enabled(true)
                .set_bloom_filter_ndv(u64::from(options.row_group_rows))
                .set_bloom_filter_fpp(options.bloom_fpp);
        }
        BloomColumns::Keys => {
            for name in dataset::primary_key(context.table) {
                let column = ColumnPath::from(*name);
                builder = builder
                    .set_column_bloom_filter_enabled(column.clone(), true)
                    .set_column_bloom_filter_ndv(column.clone(), u64::from(options.row_group_rows))
                    .set_column_bloom_filter_fpp(column, options.bloom_fpp);
            }
        }
    }
    builder.build()
}

pub(crate) fn open(
    context: &Context<'_>,
    path: &Path,
    field_ids: bool,
) -> Result<ArrowWriter<File>, GenerationError> {
    let file = File::options()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(error)?;
    ArrowWriter::try_new(
        file,
        dataset::schema(context.table, field_ids),
        Some(properties(context)),
    )
    .map_err(error)
}

pub(crate) fn write(
    context: &Context<'_>,
    path: &Path,
    field_ids: bool,
) -> Result<u64, GenerationError> {
    let mut writer = open(context, path, field_ids)?;
    let mut count = 0;
    for batch in dataset::Batches::new(context.table, context.scale, field_ids) {
        context.checkpoint()?;
        let batch = batch?;
        writer.write(&batch).map_err(error)?;
        count += batch.num_rows() as u64;
        context.progress(count);
    }
    writer.close().map_err(error)?;
    Ok(count)
}
