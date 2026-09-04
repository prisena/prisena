use super::{Context, error};
use crate::{GenerationError, dataset};
use deltalake::{
    kernel::{
        Action, StructType, engine::arrow_conversion::TryIntoKernel, transaction::CommitBuilder,
    },
    operations::create::CreateBuilder,
    protocol::{DeltaOperation, SaveMode},
    writer::{DeltaWriter, RecordBatchWriter},
};
use std::{fs, path::Path};

pub(crate) async fn write(context: &Context<'_>, path: &Path) -> Result<u64, GenerationError> {
    fs::create_dir(path).map_err(error)?;
    let location = url::Url::from_directory_path(path)
        .map_err(|_| error("The output directory must be absolute."))?;
    let schema: StructType = dataset::schema(context.table, false)
        .try_into_kernel()
        .map_err(error)?;
    let table = CreateBuilder::new()
        .with_location(location.as_str())
        .with_columns(schema.fields().cloned())
        .await
        .map_err(error)?;
    let mut writer = RecordBatchWriter::for_table(&table)
        .map_err(error)?
        .with_writer_properties(super::parquet::properties(context));
    let file_rows = context.format_options.delta.data_file_rows as usize;
    let mut count = 0;
    let mut pending_rows = 0;
    let mut actions = Vec::new();
    for batch in dataset::Batches::new(context.table, context.scale, false) {
        context.checkpoint()?;
        let batch = batch?;
        let mut offset = 0;
        while offset < batch.num_rows() {
            context.checkpoint()?;
            let rows = (file_rows - pending_rows).min(batch.num_rows() - offset);
            writer
                .write(batch.slice(offset, rows))
                .await
                .map_err(error)?;
            pending_rows += rows;
            count += rows as u64;
            offset += rows;
            // Flush on the exact accepted row boundary, even when it falls
            // inside an incoming Arrow batch. Retain only small Add actions
            // until one append transaction publishes the table's complete data.
            if pending_rows == file_rows {
                actions.extend(
                    writer
                        .flush()
                        .await
                        .map_err(error)?
                        .into_iter()
                        .map(Action::Add),
                );
                pending_rows = 0;
            }
            context.progress(count);
        }
    }
    actions.extend(
        writer
            .flush()
            .await
            .map_err(error)?
            .into_iter()
            .map(Action::Add),
    );
    context.checkpoint()?;
    CommitBuilder::default()
        .with_actions(actions)
        .build(
            Some(table.snapshot().map_err(error)?),
            table.log_store(),
            DeltaOperation::Write {
                mode: SaveMode::Append,
                partition_by: None,
                predicate: None,
            },
        )
        .await
        .map_err(error)?;
    Ok(count)
}
