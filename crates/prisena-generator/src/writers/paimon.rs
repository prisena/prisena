use super::{Context, error};
use crate::{GenerationError, dataset};
use paimon::{
    arrow::arrow_to_paimon_type,
    catalog::Identifier,
    io::FileIO,
    spec::{Schema, TableSchema},
    table::Table,
};
use std::{fs, path::Path};

pub(crate) async fn write(context: &Context<'_>, path: &Path) -> Result<u64, GenerationError> {
    fs::create_dir(path).map_err(error)?;
    let options = &context.format_options.paimon;
    let mut schema = Schema::builder()
        .option("bucket", options.bucket_count.to_string())
        .option("file.format", "parquet")
        .option(
            "target-file-size",
            format!("{} mb", options.target_file_mib),
        )
        .option(
            "write.parquet-buffer-size",
            format!("{} mb", options.parquet_buffer_mib),
        )
        .option("file.compression", options.compression.as_str())
        .option("metadata.stats-mode", options.metadata_stats.as_str())
        .option("write-only", "true");
    if options.bucket_count != -1 {
        // Fixed append buckets hash existing source keys without introducing
        // primary-key merge semantics or discarding duplicate source records.
        schema = schema.option("bucket-key", dataset::primary_key(context.table).join(","));
    }
    for column in dataset::columns(context.table) {
        schema = schema.column(
            column.name,
            arrow_to_paimon_type(&column.arrow_type(), false).map_err(error)?,
        );
    }
    let schema = TableSchema::new(0, &schema.build().map_err(error)?);
    // Serialize the upstream validated schema model; never fabricate manifests,
    // commit messages or snapshots. The upstream writer owns those artifacts.
    fs::create_dir(path.join("schema")).map_err(error)?;
    fs::write(
        path.join("schema/schema-0"),
        serde_json::to_vec(&schema).map_err(error)?,
    )
    .map_err(error)?;
    let location = path
        .to_str()
        .ok_or_else(|| error("The output path is not valid UTF-8."))?
        .to_owned();
    let file_io = FileIO::from_path(&location)
        .map_err(error)?
        .build()
        .map_err(error)?;
    let table = Table::from_resolved_schema(
        file_io,
        Identifier::new("tpch", context.table.as_str()),
        location,
        schema,
        "main",
    )
    .map_err(error)?;
    let builder = table.new_write_builder();
    let mut writer = builder.new_write().map_err(error)?;
    let mut count = 0;
    for batch in dataset::Batches::new(context.table, context.scale, false) {
        context.checkpoint()?;
        let batch = batch?;
        writer.write_arrow_batch(&batch).await.map_err(error)?;
        count += batch.num_rows() as u64;
        context.progress(count);
    }
    let messages = writer.prepare_commit().await.map_err(error)?;
    context.checkpoint()?;
    builder.new_commit().commit(messages).await.map_err(error)?;
    Ok(count)
}
