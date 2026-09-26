//! Generate the deterministic, all-Parquet Iceberg v2 fixture that
//! `test-data/materialize-table-fixtures.sh` materializes for native local QA.
//! The opt-in Silo controller that also used it was removed on 2026-09-26.
//!
//! The caller supplies both an output directory and the table location: a
//! matching `file://<output-directory>`, or the exact `s3://bucket/prefix/table`
//! location that a remote test would provision.
//! This example is not a runtime helper, catalog adapter, Tauri resource, or
//! release input.

use std::collections::HashMap;
use std::error::Error;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use datafusion::arrow::array::Int64Array;
use datafusion::arrow::datatypes::{DataType, Field, Schema as ArrowSchema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::parquet::arrow::{ArrowWriter, PARQUET_FIELD_ID_META_KEY};
use iceberg::io::FileIO;
use iceberg::spec::{
    DataContentType, DataFileBuilder, DataFileFormat, ManifestListWriter, ManifestWriterBuilder,
    NestedField, PartitionSpec, PrimitiveType, Schema, Struct, Type,
};
use serde_json::json;

const SNAPSHOT_ID: i64 = 41;
const SEQUENCE_NUMBER: i64 = 1;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args_os().skip(1);
    let output = arguments
        .next()
        .map(PathBuf::from)
        .ok_or("usage: generate_silo_fixture <output-directory> <table-uri>")?;
    let table_uri = arguments
        .next()
        .and_then(|value| value.into_string().ok())
        .ok_or("usage: generate_silo_fixture <output-directory> <table-uri>")?;
    if arguments.next().is_some() {
        return Err("generate_silo_fixture accepts exactly two arguments".into());
    }
    let expected_local_uri = format!("file://{}", output.to_string_lossy());
    if table_uri.ends_with('/')
        || (!table_uri.starts_with("s3://") && table_uri != expected_local_uri)
    {
        return Err("table-uri must be an absolute s3 URI or the exact file URI of the output directory, without a trailing slash".into());
    }
    if output.exists() && fs::read_dir(&output)?.next().is_some() {
        return Err("output directory must be empty".into());
    }

    let metadata_directory = output.join("metadata");
    let data_directory = output.join("data");
    fs::create_dir_all(&metadata_directory)?;
    fs::create_dir_all(&data_directory)?;

    let data_path = data_directory.join("rows.parquet");
    let arrow_schema = Arc::new(ArrowSchema::new([Arc::new(
        Field::new("id", DataType::Int64, false).with_metadata(HashMap::from([(
            PARQUET_FIELD_ID_META_KEY.to_owned(),
            "1".to_owned(),
        )])),
    )]));
    let batch = RecordBatch::try_new(
        Arc::clone(&arrow_schema),
        vec![Arc::new(Int64Array::from(vec![1_i64, 2, 3]))],
    )?;
    let mut parquet_writer = ArrowWriter::try_new(File::create(&data_path)?, arrow_schema, None)?;
    parquet_writer.write(&batch)?;
    parquet_writer.close()?;

    let iceberg_schema = Arc::new(
        Schema::builder()
            .with_schema_id(7)
            .with_identifier_field_ids([1])
            .with_fields([Arc::new(NestedField::required(
                1,
                "id",
                Type::Primitive(PrimitiveType::Long),
            ))])
            .build()?,
    );
    let partition_spec = PartitionSpec::unpartition_spec();
    let file_io = FileIO::new_with_fs();
    let manifest_path = metadata_directory.join("data-manifest.avro");
    let mut manifest_writer = ManifestWriterBuilder::new(
        file_io.new_output(local_path(&manifest_path))?,
        Some(SNAPSHOT_ID),
        iceberg_schema,
        partition_spec,
    )
    .build_v2_data();
    manifest_writer.add_file(
        DataFileBuilder::default()
            .content(DataContentType::Data)
            .file_path(format!("{table_uri}/data/rows.parquet"))
            .file_format(DataFileFormat::Parquet)
            .partition(Struct::empty())
            .record_count(3)
            .file_size_in_bytes(fs::metadata(&data_path)?.len())
            .partition_spec_id(0)
            .build()?,
        SEQUENCE_NUMBER,
    )?;
    let mut manifest = manifest_writer.write_manifest_file().await?;
    manifest.manifest_path = format!("{table_uri}/metadata/data-manifest.avro");

    let manifest_list_path = metadata_directory.join("snapshot.avro");
    let manifest_list_output = file_io
        .new_output(local_path(&manifest_list_path))?
        .writer()
        .await?;
    let mut manifest_list_writer =
        ManifestListWriter::v2(manifest_list_output, SNAPSHOT_ID, None, SEQUENCE_NUMBER);
    manifest_list_writer.add_manifests([manifest].into_iter())?;
    manifest_list_writer.close().await?;

    let metadata_path = metadata_directory.join("00001.metadata.json");
    fs::write(
        &metadata_path,
        serde_json::to_vec_pretty(&json!({
            "format-version": 2,
            "table-uuid": "2fca6d88-3f5c-4c6e-93f7-57fa7f26ba93",
            "location": table_uri,
            "last-sequence-number": SEQUENCE_NUMBER,
            "last-updated-ms": 1_720_000_000_000_i64,
            "last-column-id": 1,
            "schemas": [{
                "type": "struct",
                "schema-id": 7,
                "fields": [{"id": 1, "name": "id", "required": true, "type": "long"}],
                "identifier-field-ids": [1]
            }],
            "current-schema-id": 7,
            "partition-specs": [{"spec-id": 0, "fields": []}],
            "default-spec-id": 0,
            "last-partition-id": 999,
            "properties": {},
            "current-snapshot-id": SNAPSHOT_ID,
            "snapshots": [{
                "snapshot-id": SNAPSHOT_ID,
                "sequence-number": SEQUENCE_NUMBER,
                "timestamp-ms": 1_720_000_000_000_i64,
                "manifest-list": format!("{table_uri}/metadata/snapshot.avro"),
                "summary": {"operation": "append"},
                "schema-id": 7
            }],
            "snapshot-log": [{
                "timestamp-ms": 1_720_000_000_000_i64,
                "snapshot-id": SNAPSHOT_ID
            }],
            "metadata-log": [],
            "sort-orders": [{"order-id": 0, "fields": []}],
            "default-sort-order-id": 0,
            "refs": {"main": {"snapshot-id": SNAPSHOT_ID, "type": "branch"}}
        }))?,
    )?;

    for required in [data_path, manifest_path, manifest_list_path, metadata_path] {
        if !required.is_file() || fs::metadata(required)?.len() == 0 {
            return Err("fixture generation produced a missing or empty member".into());
        }
    }
    Ok(())
}

fn local_path(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
