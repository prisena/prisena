use super::{Context, error};
use crate::{
    GenerationError,
    dataset::{self, Kind},
};
use iceberg::{
    io::FileIO,
    spec::{
        DataContentType, DataFileBuilder, DataFileFormat, FormatVersion, ManifestListWriter,
        ManifestWriterBuilder, NestedField, Operation, PartitionSpec, PrimitiveType, Schema,
        Snapshot, SortOrder, Struct, Summary, TableMetadataBuilder, Type,
    },
};
use parquet::arrow::ArrowWriter;
use std::{collections::HashMap, fs, fs::File, path::Path, sync::Arc};

pub(crate) async fn write(
    context: &Context<'_>,
    path: &Path,
    published: &Path,
) -> Result<u64, GenerationError> {
    fs::create_dir(path).map_err(error)?;
    fs::create_dir(path.join("data")).map_err(error)?;
    fs::create_dir(path.join("metadata")).map_err(error)?;
    let table_uri = url::Url::from_directory_path(published)
        .map_err(|_| error("The output directory must be absolute."))?
        .to_string();
    let table_uri = table_uri.trim_end_matches('/');
    let fields = dataset::columns(context.table)
        .iter()
        .enumerate()
        .map(|(index, column)| {
            Arc::new(NestedField::required(
                (index + 1) as i32,
                column.name,
                Type::Primitive(match column.kind {
                    Kind::Long => PrimitiveType::Long,
                    Kind::Int => PrimitiveType::Int,
                    Kind::String => PrimitiveType::String,
                    Kind::Date => PrimitiveType::Date,
                    Kind::Decimal => PrimitiveType::Decimal {
                        precision: 15,
                        scale: 2,
                    },
                }),
            ))
        })
        .collect::<Vec<_>>();
    let key_names = dataset::primary_key(context.table);
    let key_ids = fields
        .iter()
        .filter(|f| key_names.contains(&f.name.as_str()))
        .map(|f| f.id)
        .collect::<Vec<_>>();
    let schema = Schema::builder()
        .with_schema_id(0)
        .with_fields(fields)
        .with_identifier_field_ids(key_ids)
        .build()
        .map_err(error)?;
    let metadata = TableMetadataBuilder::new(
        schema,
        PartitionSpec::unpartition_spec(),
        SortOrder::unsorted_order(),
        table_uri.to_owned(),
        FormatVersion::V2,
        HashMap::new(),
    )
    .map_err(error)?
    .build()
    .map_err(error)?
    .metadata;
    let data_files = write_data_files(context, &path.join("data"))?;
    let count: u64 = data_files.iter().map(|file| file.row_count).sum();
    context.checkpoint()?;
    let file_io = FileIO::new_with_fs();
    let manifest_path = path.join("metadata/data-manifest.avro");
    let snapshot_id = 1_i64;
    let mut manifest_writer = ManifestWriterBuilder::new(
        file_io
            .new_output(manifest_path.to_string_lossy())
            .map_err(error)?,
        Some(snapshot_id),
        metadata.current_schema().clone(),
        PartitionSpec::unpartition_spec(),
    )
    .build_v2_data();
    for file in data_files {
        context.checkpoint()?;
        manifest_writer
            .add_file(
                DataFileBuilder::default()
                    .content(DataContentType::Data)
                    .file_path(format!("{table_uri}/data/{}", file.name))
                    .file_format(DataFileFormat::Parquet)
                    .partition(Struct::empty())
                    .record_count(file.row_count)
                    .file_size_in_bytes(file.bytes)
                    .partition_spec_id(0)
                    .build()
                    .map_err(error)?,
                1,
            )
            .map_err(error)?;
    }
    let mut manifest = manifest_writer.write_manifest_file().await.map_err(error)?;
    manifest.manifest_path = format!("{table_uri}/metadata/data-manifest.avro");
    let list_path = path.join("metadata/snapshot.avro");
    let mut list = ManifestListWriter::v2(
        file_io
            .new_output(list_path.to_string_lossy())
            .map_err(error)?
            .writer()
            .await
            .map_err(error)?,
        snapshot_id,
        None,
        1,
    );
    list.add_manifests([manifest].into_iter()).map_err(error)?;
    list.close().await.map_err(error)?;
    let snapshot = Snapshot::builder()
        .with_snapshot_id(snapshot_id)
        .with_sequence_number(1)
        .with_timestamp_ms(chrono::Utc::now().timestamp_millis())
        .with_manifest_list(format!("{table_uri}/metadata/snapshot.avro"))
        .with_summary(Summary {
            operation: Operation::Append,
            additional_properties: HashMap::from([
                ("added-records".to_owned(), count.to_string()),
                ("total-records".to_owned(), count.to_string()),
            ]),
        })
        .with_schema_id(metadata.current_schema_id())
        .build();
    let metadata = TableMetadataBuilder::new_from_metadata(metadata, None)
        .set_branch_snapshot(snapshot, "main")
        .map_err(error)?
        .build()
        .map_err(error)?
        .metadata;
    fs::write(
        path.join("metadata/00001.metadata.json"),
        serde_json::to_vec_pretty(&metadata).map_err(error)?,
    )
    .map_err(error)?;
    Ok(count)
}

struct WrittenDataFile {
    name: String,
    row_count: u64,
    bytes: u64,
}

fn write_data_files(
    context: &Context<'_>,
    directory: &Path,
) -> Result<Vec<WrittenDataFile>, GenerationError> {
    let file_rows = context.format_options.iceberg.data_file_rows as usize;
    let mut files = Vec::new();
    let mut writer = None::<ArrowWriter<File>>;
    let mut pending_rows = 0;
    let mut count = 0;
    for batch in dataset::Batches::new(context.table, context.scale, true) {
        context.checkpoint()?;
        let batch = batch?;
        let mut offset = 0;
        while offset < batch.num_rows() {
            context.checkpoint()?;
            if writer.is_none() {
                writer = Some(super::parquet::open(
                    context,
                    &directory.join(data_file_name(files.len())),
                    true,
                )?);
            }
            let rows = (file_rows - pending_rows).min(batch.num_rows() - offset);
            writer
                .as_mut()
                .expect("writer opened before the current slice")
                .write(&batch.slice(offset, rows))
                .map_err(error)?;
            pending_rows += rows;
            count += rows as u64;
            offset += rows;
            if pending_rows == file_rows {
                files.push(close_data_file(
                    writer.take().expect("current writer owns these rows"),
                    directory,
                    files.len(),
                    pending_rows,
                )?);
                pending_rows = 0;
            }
            context.progress(count);
        }
    }
    if let Some(writer) = writer {
        files.push(close_data_file(
            writer,
            directory,
            files.len(),
            pending_rows,
        )?);
    }
    Ok(files)
}

fn data_file_name(index: usize) -> String {
    format!("rows-{index:05}.parquet")
}

fn close_data_file(
    writer: ArrowWriter<File>,
    directory: &Path,
    index: usize,
    rows: usize,
) -> Result<WrittenDataFile, GenerationError> {
    writer.close().map_err(error)?;
    let name = data_file_name(index);
    let bytes = fs::metadata(directory.join(&name)).map_err(error)?.len();
    Ok(WrittenDataFile {
        name,
        row_count: rows as u64,
        bytes,
    })
}
