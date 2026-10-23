// Adapted from spikes/iceberg-df54-route/tests/exact_snapshot_query.rs.
// Fixture semantics originate in archive/v1-formats-20260926; generated anew
// with the exact official revisions named in this spike manifest.
use crate::frozen_storage::FrozenInventory;
use bytes::Bytes;
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow_array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema as ArrowSchema};
use datafusion::prelude::SessionContext;
use iceberg::TableIdent;
use iceberg::io::FileIO;
use iceberg::metadata_columns::{
    RESERVED_COL_NAME_DELETE_FILE_PATH, RESERVED_COL_NAME_DELETE_FILE_POS,
    RESERVED_FIELD_ID_DELETE_FILE_PATH, RESERVED_FIELD_ID_DELETE_FILE_POS,
};
use iceberg::spec::{
    DataContentType, DataFileBuilder, DataFileFormat, Literal, ManifestListWriter,
    ManifestWriterBuilder, NestedField, PartitionSpec, PrimitiveType, Schema, Struct,
    TableMetadata, Transform, Type,
};
use iceberg::table::Table;
use iceberg_datafusion::IcebergStaticTableProvider;
use parquet::arrow::{ArrowWriter, PARQUET_FIELD_ID_META_KEY};
use serde_json::json;
use tempfile::TempDir;

pub(super) const SNAPSHOT_ID: i64 = 9_007_199_254_740_993;
pub(super) const CURRENT_SNAPSHOT_ID: i64 = SNAPSHOT_ID + 1;
const SEQUENCE_NUMBER: i64 = 7;

pub(super) struct Fixture {
    pub(super) _temp: TempDir,
    pub(super) metadata: TableMetadata,
}

#[tokio::test]
async fn exact_df55_provider_applies_position_and_equality_deletes() {
    let fixture = build_fixture().await;
    assert_eq!(
        fixture
            .metadata
            .current_snapshot()
            .expect("current Snapshot")
            .snapshot_id(),
        CURRENT_SNAPSHOT_ID
    );
    let inventory = freeze_fixture(fixture._temp.path());
    let table = cache_disabled_static_table(
        fixture.metadata,
        TableIdent::from_strs(["prisena", "exact_snapshot"]).expect("table ident"),
        inventory.file_io(),
    );
    let provider = IcebergStaticTableProvider::try_new_from_table_snapshot(table, SNAPSHOT_ID)
        .await
        .expect("snapshot-specific DF55 provider");

    let context = SessionContext::new();
    context
        .register_table("data", Arc::new(provider))
        .expect("register exact provider");
    let batches = context
        .sql("SELECT id, region FROM data ORDER BY id")
        .await
        .expect("plan exact snapshot query")
        .collect()
        .await
        .expect("execute exact snapshot query");

    let mut rows = Vec::new();
    for batch in batches {
        let ids = batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .expect("id array");
        let regions = batch
            .column(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .expect("region array");
        for row in 0..batch.num_rows() {
            rows.push((ids.value(row), regions.value(row).to_owned()));
        }
    }

    assert_eq!(rows, vec![(1, "east".to_owned()), (4, "west".to_owned())]);
    assert!(inventory.reads() > 0);
    assert_eq!(inventory.denied_reads(), 0);
    assert_eq!(inventory.denied_mutations(), 0);
}

#[tokio::test]
async fn exact_df55_provider_reads_a_v1_snapshot_without_refreshing() {
    let fixture = build_v1_fixture().await;
    assert_eq!(
        fixture
            .metadata
            .current_snapshot()
            .expect("current v1 Snapshot")
            .snapshot_id(),
        CURRENT_SNAPSHOT_ID
    );
    let inventory = freeze_fixture(fixture._temp.path());
    let table = cache_disabled_static_table(
        fixture.metadata,
        TableIdent::from_strs(["prisena", "v1_snapshot"]).expect("table ident"),
        inventory.file_io(),
    );
    let provider = IcebergStaticTableProvider::try_new_from_table_snapshot(table, SNAPSHOT_ID)
        .await
        .expect("v1 snapshot-specific provider");
    let context = SessionContext::new();
    context
        .register_table("data", Arc::new(provider))
        .expect("register v1 provider");
    let batches = context
        .sql("SELECT id FROM data ORDER BY id")
        .await
        .expect("plan v1 query")
        .collect()
        .await
        .expect("execute v1 query");
    let ids = batches
        .iter()
        .flat_map(|batch| {
            batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .expect("id array")
                .values()
                .iter()
                .copied()
        })
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![1, 2, 3, 4]);
}

#[tokio::test]
async fn current_empty_snapshot_does_not_leak_into_the_exact_historical_provider() {
    let fixture = build_fixture().await;
    let inventory = freeze_fixture(fixture._temp.path());
    let table = cache_disabled_static_table(
        fixture.metadata,
        TableIdent::from_strs(["prisena", "empty_current_snapshot"]).expect("table ident"),
        inventory.file_io(),
    );
    let provider =
        IcebergStaticTableProvider::try_new_from_table_snapshot(table, CURRENT_SNAPSHOT_ID)
            .await
            .expect("exact empty Snapshot provider");
    let context = SessionContext::new();
    context
        .register_table("data", Arc::new(provider))
        .expect("register empty provider");
    let batches = context
        .sql("SELECT id FROM data")
        .await
        .expect("plan empty Snapshot")
        .collect()
        .await
        .expect("execute empty Snapshot");
    assert_eq!(batches.iter().map(RecordBatch::num_rows).sum::<usize>(), 0);
}

#[tokio::test]
async fn field_ids_preserve_a_renamed_column_and_projection_filter_limit_are_exact() {
    let fixture = build_fixture().await;
    let inventory = freeze_fixture(fixture._temp.path());
    let table = cache_disabled_static_table(
        fixture.metadata,
        TableIdent::from_strs(["prisena", "renamed_projection"]).expect("table ident"),
        inventory.file_io(),
    );
    let provider = IcebergStaticTableProvider::try_new_from_table_snapshot(table, SNAPSHOT_ID)
        .await
        .expect("exact renamed-schema provider");
    let context = SessionContext::new();
    context
        .register_table("data", Arc::new(provider))
        .expect("register renamed-schema provider");
    let dataframe = context
        .sql("SELECT region FROM data WHERE id >= 2 ORDER BY id LIMIT 1")
        .await
        .expect("plan projected filtered limited query");
    let plan = dataframe
        .create_physical_plan()
        .await
        .expect("physical query plan");
    let displayed = datafusion::physical_plan::displayable(plan.as_ref())
        .indent(false)
        .to_string();
    assert!(displayed.contains("format=iceberg"), "{displayed}");
    assert!(displayed.contains("projection=[id, region]"), "{displayed}");
    assert!(displayed.contains("id >= 2"), "{displayed}");
    assert!(displayed.contains("TopK(fetch=1)"), "{displayed}");
    let batches = datafusion::physical_plan::collect(plan, context.task_ctx())
        .await
        .expect("execute projected filtered limited query");
    let regions = batches
        .iter()
        .flat_map(|batch| {
            batch
                .column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .expect("renamed region array")
                .iter()
                .map(|value| value.expect("required region").to_owned())
        })
        .collect::<Vec<_>>();
    // id=2 is removed by the position delete; id=3 is removed by the equality
    // delete; the exact first surviving row is id=4 / west.
    assert_eq!(regions, vec!["west"]);
}

#[tokio::test]
async fn partition_transform_evolution_prunes_data_tasks_and_associates_deletes_exactly() {
    let fixture = build_partition_evolution_fixture().await;
    assert!(
        fixture.missing_west_files.iter().all(|path| !path.exists()),
        "west task sent to execution would make this query fail"
    );
    let inventory = freeze_fixture(fixture._temp.path());
    let table = cache_disabled_static_table(
        fixture.metadata,
        TableIdent::from_strs(["prisena", "partition_evolution"]).expect("table ident"),
        inventory.file_io(),
    );
    let provider = IcebergStaticTableProvider::try_new_from_table_snapshot(table, SNAPSHOT_ID)
        .await
        .expect("partition-evolved provider");
    let context = SessionContext::new();
    context
        .register_table("data", Arc::new(provider))
        .expect("register partition-evolved provider");
    let batches = context
        .sql("SELECT id FROM data WHERE region = 'east' ORDER BY id")
        .await
        .expect("plan partition-pruned query")
        .collect()
        .await
        .expect("only the two east tasks may execute");
    let ids = batches
        .iter()
        .flat_map(|batch| {
            batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .expect("partition query id array")
                .values()
                .iter()
                .copied()
        })
        .collect::<Vec<_>>();
    // The new-spec position delete applies at the inclusive sequence boundary
    // and removes 31. The old-spec equality delete at the same sequence, the
    // older position delete, and the high-sequence west-partition equality
    // delete are all active Snapshot members but unattached to id=11.
    assert_eq!(ids, vec![11]);
}

pub(super) struct PartitionEvolutionFixture {
    pub(super) _temp: TempDir,
    pub(super) metadata: TableMetadata,
    missing_west_files: Vec<PathBuf>,
}

pub(super) async fn build_partition_evolution_fixture() -> PartitionEvolutionFixture {
    let temp = TempDir::new().expect("temporary partition-evolution fixture");
    let root = temp.path().join("table");
    let metadata_dir = root.join("metadata");
    let data_dir = root.join("data");
    fs::create_dir_all(&metadata_dir).expect("metadata directory");
    fs::create_dir_all(&data_dir).expect("data directory");

    let old_east = data_dir.join("old-spec-east.parquet");
    let old_west = data_dir.join("old-spec-west-must-not-read.parquet");
    let new_east = data_dir.join("new-spec-east.parquet");
    let new_west = data_dir.join("new-spec-west-must-not-read.parquet");
    write_rows_file(&old_east, &[11], &["east"], "region");
    write_rows_file(&new_east, &[31], &["east"], "region");

    let schema = Arc::new(
        Schema::builder()
            .with_schema_id(1)
            .with_fields([
                Arc::new(NestedField::required(
                    1,
                    "id",
                    Type::Primitive(PrimitiveType::Long),
                )),
                Arc::new(NestedField::required(
                    2,
                    "region",
                    Type::Primitive(PrimitiveType::String),
                )),
            ])
            .build()
            .expect("partition-evolution schema"),
    );
    let old_spec = PartitionSpec::builder(schema.clone())
        .with_spec_id(5)
        .add_partition_field("region", "region_identity", Transform::Identity)
        .expect("old identity partition field")
        .build()
        .expect("old identity spec");
    let new_spec = PartitionSpec::builder(schema.clone())
        .with_spec_id(6)
        .add_partition_field("region", "region_prefix", Transform::Truncate(1))
        .expect("new truncate partition field")
        .build()
        .expect("new truncate spec");
    let file_io = FileIO::new_with_fs();

    let old_manifest_path = metadata_dir.join("old-spec-manifest.avro");
    let mut old_writer = ManifestWriterBuilder::new(
        file_io
            .new_output(path_string(&old_manifest_path))
            .expect("old Manifest output"),
        Some(SNAPSHOT_ID),
        schema.clone(),
        old_spec.clone(),
    )
    .build_v2_data();
    for (path, partition, count) in [(&old_east, "east", 1_u64), (&old_west, "west", 1_u64)] {
        old_writer
            .add_file(
                DataFileBuilder::default()
                    .content(DataContentType::Data)
                    .file_path(path_string(path))
                    .file_format(DataFileFormat::Parquet)
                    .partition(Struct::from_iter([Some(Literal::string(partition))]))
                    .record_count(count)
                    .file_size_in_bytes(if path.exists() { file_size(path) } else { 1 })
                    .partition_spec_id(5)
                    .build()
                    .expect("old-spec data declaration"),
                1,
            )
            .expect("old-spec Manifest entry");
    }
    let old_manifest = old_writer
        .write_manifest_file()
        .await
        .expect("write old-spec Manifest");

    let new_manifest_path = metadata_dir.join("new-spec-manifest.avro");
    let mut new_writer = ManifestWriterBuilder::new(
        file_io
            .new_output(path_string(&new_manifest_path))
            .expect("new Manifest output"),
        Some(SNAPSHOT_ID),
        schema.clone(),
        new_spec.clone(),
    )
    .build_v2_data();
    for (path, partition, count) in [(&new_east, "e", 1_u64), (&new_west, "w", 1_u64)] {
        new_writer
            .add_file(
                DataFileBuilder::default()
                    .content(DataContentType::Data)
                    .file_path(path_string(path))
                    .file_format(DataFileFormat::Parquet)
                    .partition(Struct::from_iter([Some(Literal::string(partition))]))
                    .record_count(count)
                    .file_size_in_bytes(if path.exists() { file_size(path) } else { 1 })
                    .partition_spec_id(6)
                    .build()
                    .expect("new-spec data declaration"),
                2,
            )
            .expect("new-spec Manifest entry");
    }
    let new_manifest = new_writer
        .write_manifest_file()
        .await
        .expect("write new-spec Manifest");

    let same_sequence_eq = data_dir.join("old-east-same-sequence-equality.parquet");
    let wrong_partition_eq = data_dir.join("old-west-equality.parquet");
    let older_position = data_dir.join("old-east-older-position.parquet");
    let applying_position = data_dir.join("new-east-position.parquet");
    write_equality_delete_file(&same_sequence_eq, &[11]);
    write_equality_delete_file(&wrong_partition_eq, &[11]);
    write_position_delete_file(&older_position, &old_east, &[0]);
    write_position_delete_file(&applying_position, &new_east, &[0]);

    let old_delete_manifest_path = metadata_dir.join("old-spec-delete-manifest.avro");
    let mut old_delete_writer = ManifestWriterBuilder::new(
        file_io
            .new_output(path_string(&old_delete_manifest_path))
            .expect("old delete Manifest output"),
        Some(SNAPSHOT_ID),
        schema.clone(),
        old_spec,
    )
    .build_v2_deletes();
    for (path, content, partition, sequence) in [
        (
            &same_sequence_eq,
            DataContentType::EqualityDeletes,
            "east",
            1_i64,
        ),
        (
            &wrong_partition_eq,
            DataContentType::EqualityDeletes,
            "west",
            3_i64,
        ),
        (
            &older_position,
            DataContentType::PositionDeletes,
            "east",
            0_i64,
        ),
    ] {
        old_delete_writer
            .add_file(
                DataFileBuilder::default()
                    .content(content)
                    .file_path(path_string(path))
                    .file_format(DataFileFormat::Parquet)
                    .partition(Struct::from_iter([Some(Literal::string(partition))]))
                    .record_count(1)
                    .file_size_in_bytes(file_size(path))
                    .equality_ids((content == DataContentType::EqualityDeletes).then_some(vec![1]))
                    .partition_spec_id(5)
                    .build()
                    .expect("old-spec delete declaration"),
                sequence,
            )
            .expect("old-spec delete entry");
    }
    let old_delete_manifest = old_delete_writer
        .write_manifest_file()
        .await
        .expect("write old-spec delete Manifest");

    let new_delete_manifest_path = metadata_dir.join("new-spec-delete-manifest.avro");
    let mut new_delete_writer = ManifestWriterBuilder::new(
        file_io
            .new_output(path_string(&new_delete_manifest_path))
            .expect("new delete Manifest output"),
        Some(SNAPSHOT_ID),
        schema,
        new_spec,
    )
    .build_v2_deletes();
    new_delete_writer
        .add_file(
            DataFileBuilder::default()
                .content(DataContentType::PositionDeletes)
                .file_path(path_string(&applying_position))
                .file_format(DataFileFormat::Parquet)
                .partition(Struct::from_iter([Some(Literal::string("e"))]))
                .record_count(1)
                .file_size_in_bytes(file_size(&applying_position))
                .partition_spec_id(6)
                .build()
                .expect("applying position-delete declaration"),
            2,
        )
        .expect("applying position-delete entry");
    let new_delete_manifest = new_delete_writer
        .write_manifest_file()
        .await
        .expect("write new-spec delete Manifest");

    let manifest_list_path = metadata_dir.join("snapshot.avro");
    let output = file_io
        .new_output(path_string(&manifest_list_path))
        .expect("partition-evolution manifest-list output")
        .writer()
        .await
        .expect("partition-evolution manifest-list writer");
    let mut list_writer = ManifestListWriter::v2(output, SNAPSHOT_ID, None, 3);
    list_writer
        .add_manifests(
            [
                old_manifest,
                new_manifest,
                old_delete_manifest,
                new_delete_manifest,
            ]
            .into_iter(),
        )
        .expect("partition-evolution Manifest occurrences");
    list_writer
        .close()
        .await
        .expect("write partition-evolution manifest list");

    let metadata = serde_json::from_value(json!({
        "format-version": 2,
        "table-uuid": "adb788ba-d4fa-40ca-a312-b89bedbf987a",
        "location": path_string(&root),
        "last-sequence-number": 3,
        "last-updated-ms": 1_720_000_000_000_i64,
        "last-column-id": 2,
        "schemas": [{
            "type": "struct",
            "schema-id": 1,
            "fields": [
                {"id": 1, "name": "id", "required": true, "type": "long"},
                {"id": 2, "name": "region", "required": true, "type": "string"}
            ]
        }],
        "current-schema-id": 1,
        "partition-specs": [
            {"spec-id": 5, "fields": [{
                "source-id": 2, "field-id": 1000, "name": "region_identity", "transform": "identity"
            }]},
            {"spec-id": 6, "fields": [{
                "source-id": 2, "field-id": 1001, "name": "region_prefix", "transform": "truncate[1]"
            }]}
        ],
        "default-spec-id": 6,
        "last-partition-id": 1001,
        "properties": {},
        "current-snapshot-id": SNAPSHOT_ID,
        "snapshots": [{
            "snapshot-id": SNAPSHOT_ID,
            "sequence-number": 3,
            "timestamp-ms": 1_720_000_000_000_i64,
            "manifest-list": path_string(&manifest_list_path),
            "summary": {"operation": "append"},
            "schema-id": 1
        }],
        "snapshot-log": [{"timestamp-ms": 1_720_000_000_000_i64, "snapshot-id": SNAPSHOT_ID}],
        "metadata-log": [],
        "sort-orders": [{"order-id": 0, "fields": []}],
        "default-sort-order-id": 0,
        "refs": {"main": {"snapshot-id": SNAPSHOT_ID, "type": "branch"}}
    }))
    .expect("parse partition-evolution metadata");
    PartitionEvolutionFixture {
        _temp: temp,
        metadata,
        missing_west_files: vec![old_west, new_west],
    }
}

pub(super) async fn build_fixture() -> Fixture {
    let temp = TempDir::new().expect("temporary Iceberg query fixture");
    let root = temp.path().join("table");
    let metadata_dir = root.join("metadata");
    let data_dir = root.join("data");
    fs::create_dir_all(&metadata_dir).expect("metadata directory");
    fs::create_dir_all(&data_dir).expect("data directory");

    let data_path = data_dir.join("rows.parquet");
    write_data_file(&data_path);
    let position_delete_path = data_dir.join("position-deletes.parquet");
    write_position_delete_file(&position_delete_path, &data_path, &[1]);
    let equality_delete_path = data_dir.join("equality-deletes.parquet");
    write_equality_delete_file(&equality_delete_path, &[3]);

    let schema = Arc::new(
        Schema::builder()
            .with_schema_id(1)
            .with_identifier_field_ids([1])
            .with_fields([
                Arc::new(NestedField::required(
                    1,
                    "id",
                    Type::Primitive(PrimitiveType::Long),
                )),
                Arc::new(NestedField::required(
                    2,
                    "region",
                    Type::Primitive(PrimitiveType::String),
                )),
            ])
            .build()
            .expect("Iceberg schema"),
    );
    let partition_spec = PartitionSpec::unpartition_spec();
    let file_io = FileIO::new_with_fs();

    let data_manifest_path = metadata_dir.join("data-manifest.avro");
    let mut data_manifest_writer = ManifestWriterBuilder::new(
        file_io
            .new_output(path_string(&data_manifest_path))
            .expect("data manifest output"),
        Some(SNAPSHOT_ID),
        schema.clone(),
        partition_spec.clone(),
    )
    .build_v2_data();
    data_manifest_writer
        .add_file(
            DataFileBuilder::default()
                .content(DataContentType::Data)
                .file_path(path_string(&data_path))
                .file_format(DataFileFormat::Parquet)
                .partition(Struct::empty())
                .record_count(4)
                .file_size_in_bytes(file_size(&data_path))
                .partition_spec_id(0)
                .build()
                .expect("data file identity"),
            1,
        )
        .expect("add data file");
    let data_manifest = data_manifest_writer
        .write_manifest_file()
        .await
        .expect("write data manifest");

    let position_manifest_path = metadata_dir.join("position-delete-manifest.avro");
    let mut position_manifest_writer = ManifestWriterBuilder::new(
        file_io
            .new_output(path_string(&position_manifest_path))
            .expect("position manifest output"),
        Some(SNAPSHOT_ID),
        schema.clone(),
        partition_spec.clone(),
    )
    .build_v2_deletes();
    position_manifest_writer
        .add_file(
            DataFileBuilder::default()
                .content(DataContentType::PositionDeletes)
                .file_path(path_string(&position_delete_path))
                .file_format(DataFileFormat::Parquet)
                .partition(Struct::empty())
                .record_count(1)
                .file_size_in_bytes(file_size(&position_delete_path))
                .partition_spec_id(0)
                .build()
                .expect("position delete identity"),
            2,
        )
        .expect("add position delete");
    let position_manifest = position_manifest_writer
        .write_manifest_file()
        .await
        .expect("write position manifest");

    let equality_manifest_path = metadata_dir.join("equality-delete-manifest.avro");
    let mut equality_manifest_writer = ManifestWriterBuilder::new(
        file_io
            .new_output(path_string(&equality_manifest_path))
            .expect("equality manifest output"),
        Some(SNAPSHOT_ID),
        schema,
        partition_spec,
    )
    .build_v2_deletes();
    equality_manifest_writer
        .add_file(
            DataFileBuilder::default()
                .content(DataContentType::EqualityDeletes)
                .file_path(path_string(&equality_delete_path))
                .file_format(DataFileFormat::Parquet)
                .partition(Struct::empty())
                .record_count(1)
                .file_size_in_bytes(file_size(&equality_delete_path))
                .equality_ids(Some(vec![1]))
                .partition_spec_id(0)
                .build()
                .expect("equality delete identity"),
            3,
        )
        .expect("add equality delete");
    let equality_manifest = equality_manifest_writer
        .write_manifest_file()
        .await
        .expect("write equality manifest");

    let manifest_list_path = metadata_dir.join("snapshot.avro");
    let manifest_list_output = file_io
        .new_output(path_string(&manifest_list_path))
        .expect("manifest list output")
        .writer()
        .await
        .expect("manifest list writer");
    let mut manifest_list_writer =
        ManifestListWriter::v2(manifest_list_output, SNAPSHOT_ID, None, SEQUENCE_NUMBER);
    manifest_list_writer
        .add_manifests([data_manifest, position_manifest, equality_manifest].into_iter())
        .expect("manifest list entries");
    manifest_list_writer
        .close()
        .await
        .expect("write manifest list");

    let current_manifest_list_path = metadata_dir.join("current-empty-snapshot.avro");
    let current_output = file_io
        .new_output(path_string(&current_manifest_list_path))
        .expect("current manifest-list output")
        .writer()
        .await
        .expect("current manifest-list writer");
    ManifestListWriter::v2(
        current_output,
        CURRENT_SNAPSHOT_ID,
        Some(SNAPSHOT_ID),
        SEQUENCE_NUMBER + 1,
    )
    .close()
    .await
    .expect("write empty current manifest list");

    let metadata = serde_json::from_value(json!({
        "format-version": 2,
        "table-uuid": "1dfacd03-2f6e-4939-91ac-995f523806f7",
        "location": path_string(&root),
        "last-sequence-number": SEQUENCE_NUMBER + 1,
        "last-updated-ms": 1_720_000_000_000_i64,
        "last-column-id": 2,
        "schemas": [
            {
                "type": "struct",
                "schema-id": 0,
                "identifier-field-ids": [1],
                "fields": [
                    {"id": 1, "name": "id", "required": true, "type": "long"},
                    {"id": 2, "name": "region_before_rename", "required": true, "type": "string"}
                ]
            },
            {
                "type": "struct",
                "schema-id": 1,
                "identifier-field-ids": [1],
                "fields": [
                    {"id": 1, "name": "id", "required": true, "type": "long"},
                    {"id": 2, "name": "region", "required": true, "type": "string"}
                ]
            }
        ],
        "current-schema-id": 1,
        "partition-specs": [{"spec-id": 0, "fields": []}],
        "default-spec-id": 0,
        "last-partition-id": 999,
        "properties": {},
        "current-snapshot-id": CURRENT_SNAPSHOT_ID,
        "snapshots": [
            {
                "snapshot-id": SNAPSHOT_ID,
                "sequence-number": SEQUENCE_NUMBER,
                "timestamp-ms": 1_720_000_000_000_i64,
                "manifest-list": path_string(&manifest_list_path),
                "summary": {"operation": "overwrite"},
                "schema-id": 1
            },
            {
                "snapshot-id": CURRENT_SNAPSHOT_ID,
                "parent-snapshot-id": SNAPSHOT_ID,
                "sequence-number": SEQUENCE_NUMBER + 1,
                "timestamp-ms": 1_720_000_000_001_i64,
                "manifest-list": path_string(&current_manifest_list_path),
                "summary": {"operation": "delete"},
                "schema-id": 1
            }
        ],
        "snapshot-log": [
            {"timestamp-ms": 1_720_000_000_000_i64, "snapshot-id": SNAPSHOT_ID},
            {"timestamp-ms": 1_720_000_000_001_i64, "snapshot-id": CURRENT_SNAPSHOT_ID}
        ],
        "metadata-log": [],
        "sort-orders": [{"order-id": 0, "fields": []}],
        "default-sort-order-id": 0,
        "refs": {"main": {"snapshot-id": CURRENT_SNAPSHOT_ID, "type": "branch"}}
    }))
    .expect("parse retained metadata");

    Fixture {
        _temp: temp,
        metadata,
    }
}

pub(super) async fn build_v1_fixture() -> Fixture {
    let temp = TempDir::new().expect("temporary Iceberg v1 fixture");
    let root = temp.path().join("table");
    let metadata_dir = root.join("metadata");
    let data_dir = root.join("data");
    fs::create_dir_all(&metadata_dir).expect("metadata directory");
    fs::create_dir_all(&data_dir).expect("data directory");
    let data_path = data_dir.join("rows.parquet");
    write_data_file(&data_path);

    let schema = Arc::new(
        Schema::builder()
            .with_schema_id(0)
            .with_fields([
                Arc::new(NestedField::required(
                    1,
                    "id",
                    Type::Primitive(PrimitiveType::Long),
                )),
                Arc::new(NestedField::required(
                    2,
                    "region",
                    Type::Primitive(PrimitiveType::String),
                )),
            ])
            .build()
            .expect("v1 schema"),
    );
    let partition_spec = PartitionSpec::unpartition_spec();
    let file_io = FileIO::new_with_fs();
    let manifest_path = metadata_dir.join("manifest.avro");
    let mut manifest_writer = ManifestWriterBuilder::new(
        file_io
            .new_output(path_string(&manifest_path))
            .expect("v1 Manifest output"),
        Some(SNAPSHOT_ID),
        schema,
        partition_spec,
    )
    .build_v1();
    manifest_writer
        .add_file(
            DataFileBuilder::default()
                .content(DataContentType::Data)
                .file_path(path_string(&data_path))
                .file_format(DataFileFormat::Parquet)
                .partition(Struct::empty())
                .record_count(4)
                .file_size_in_bytes(file_size(&data_path))
                .partition_spec_id(0)
                .build()
                .expect("v1 data file"),
            0,
        )
        .expect("add v1 data file");
    let manifest = manifest_writer
        .write_manifest_file()
        .await
        .expect("write v1 Manifest");
    let manifest_list_path = metadata_dir.join("snapshot.avro");
    let output = file_io
        .new_output(path_string(&manifest_list_path))
        .expect("v1 manifest list output")
        .writer()
        .await
        .expect("v1 manifest list writer");
    let mut list_writer = ManifestListWriter::v1(output, SNAPSHOT_ID, None);
    list_writer
        .add_manifests([manifest].into_iter())
        .expect("v1 manifest list entry");
    list_writer.close().await.expect("write v1 manifest list");

    let current_manifest_list_path = metadata_dir.join("current-empty-snapshot.avro");
    let current_output = file_io
        .new_output(path_string(&current_manifest_list_path))
        .expect("current v1 manifest-list output")
        .writer()
        .await
        .expect("current v1 manifest-list writer");
    ManifestListWriter::v1(current_output, CURRENT_SNAPSHOT_ID, Some(SNAPSHOT_ID))
        .close()
        .await
        .expect("write empty current v1 manifest list");

    let metadata = serde_json::from_value(json!({
        "format-version": 1,
        "table-uuid": "b46b8145-82b5-4e31-9f08-9821f434a129",
        "location": path_string(&root),
        "last-updated-ms": 1_720_000_000_000_i64,
        "last-column-id": 2,
        "schema": {
            "type": "struct",
            "fields": [
                {"id": 1, "name": "id", "required": true, "type": "long"},
                {"id": 2, "name": "region", "required": true, "type": "string"}
            ]
        },
        "partition-spec": [],
        "properties": {},
        "current-snapshot-id": CURRENT_SNAPSHOT_ID,
        "snapshots": [
            {
                "snapshot-id": SNAPSHOT_ID,
                "timestamp-ms": 1_720_000_000_000_i64,
                "manifest-list": path_string(&manifest_list_path),
                "summary": {"operation": "append"}
            },
            {
                "snapshot-id": CURRENT_SNAPSHOT_ID,
                "parent-snapshot-id": SNAPSHOT_ID,
                "timestamp-ms": 1_720_000_000_001_i64,
                "manifest-list": path_string(&current_manifest_list_path),
                "summary": {"operation": "delete"}
            }
        ],
        "snapshot-log": [
            {"timestamp-ms": 1_720_000_000_000_i64, "snapshot-id": SNAPSHOT_ID},
            {"timestamp-ms": 1_720_000_000_001_i64, "snapshot-id": CURRENT_SNAPSHOT_ID}
        ],
        "metadata-log": []
    }))
    .expect("parse v1 metadata");
    Fixture {
        _temp: temp,
        metadata,
    }
}

fn write_data_file(path: &Path) {
    write_rows_file(
        path,
        &[1, 2, 3, 4],
        &["east", "east", "west", "west"],
        "region_before_rename",
    );
}

fn write_rows_file(path: &Path, ids: &[i64], regions: &[&str], region_name: &str) {
    assert_eq!(ids.len(), regions.len());
    let schema = Arc::new(ArrowSchema::new(vec![
        field_with_id("id", DataType::Int64, 1),
        field_with_id(region_name, DataType::Utf8, 2),
    ]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(Int64Array::from(ids.to_vec())) as ArrayRef,
            Arc::new(StringArray::from(regions.to_vec())) as ArrayRef,
        ],
    )
    .expect("data batch");
    write_parquet(path, schema, &batch);
}

pub(super) fn cache_disabled_static_table(
    metadata: TableMetadata,
    identifier: TableIdent,
    file_io: FileIO,
) -> Table {
    Table::builder()
        .metadata(metadata)
        .identifier(identifier)
        .file_io(file_io)
        .runtime(iceberg::Runtime::try_current().expect("current Iceberg runtime"))
        .readonly(true)
        .disable_cache()
        .build()
        .expect("cache-disabled static table")
}

fn write_position_delete_file(path: &Path, data_path: &Path, positions: &[i64]) {
    let schema = Arc::new(ArrowSchema::new(vec![
        field_with_id(
            RESERVED_COL_NAME_DELETE_FILE_PATH,
            DataType::Utf8,
            RESERVED_FIELD_ID_DELETE_FILE_PATH,
        ),
        field_with_id(
            RESERVED_COL_NAME_DELETE_FILE_POS,
            DataType::Int64,
            RESERVED_FIELD_ID_DELETE_FILE_POS,
        ),
    ]));
    let data_location = path_string(data_path);
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(StringArray::from_iter_values(std::iter::repeat_n(
                data_location,
                positions.len(),
            ))) as ArrayRef,
            Arc::new(Int64Array::from(positions.to_vec())) as ArrayRef,
        ],
    )
    .expect("position delete batch");
    write_parquet(path, schema, &batch);
}

fn write_equality_delete_file(path: &Path, ids: &[i64]) {
    let schema = Arc::new(ArrowSchema::new(vec![field_with_id(
        "id",
        DataType::Int64,
        1,
    )]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![Arc::new(Int64Array::from(ids.to_vec())) as ArrayRef],
    )
    .expect("equality delete batch");
    write_parquet(path, schema, &batch);
}

fn write_parquet(path: &Path, schema: Arc<ArrowSchema>, batch: &RecordBatch) {
    let file = File::create(path).expect("create Parquet fixture");
    let mut writer = ArrowWriter::try_new(file, schema, None).expect("Parquet writer");
    writer.write(batch).expect("write Parquet batch");
    writer.close().expect("close Parquet fixture");
}

fn field_with_id(name: &str, data_type: DataType, field_id: i32) -> Field {
    Field::new(name, data_type, false).with_metadata(HashMap::from([(
        PARQUET_FIELD_ID_META_KEY.to_owned(),
        field_id.to_string(),
    )]))
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn file_size(path: &PathBuf) -> u64 {
    fs::metadata(path).expect("fixture metadata").len()
}

/// Explicitly freeze only the disposable fixture tree after writing it.
/// These tiny test fixtures are fully copied; this is not product I/O or a
/// claim that arbitrary datasets may be retained in memory.
pub(super) fn freeze_fixture(root: &Path) -> FrozenInventory {
    const MAX_BYTES: usize = 16 * 1024 * 1024;
    fn visit(path: &Path, entries: &mut BTreeMap<String, Bytes>, bytes: &mut usize, depth: u32) {
        assert!(depth <= 8, "probe fixture depth bound");
        for entry in fs::read_dir(path).expect("fixture directory") {
            let path = entry.expect("fixture entry").path();
            let metadata = fs::symlink_metadata(&path).expect("fixture metadata");
            assert!(!metadata.file_type().is_symlink());
            if metadata.is_dir() {
                visit(&path, entries, bytes, depth + 1);
            } else {
                assert!(metadata.is_file());
                assert!(entries.len() < 128, "probe fixture member bound");
                let remaining = MAX_BYTES.checked_sub(*bytes).expect("fixture byte bound");
                let declared = usize::try_from(metadata.len()).expect("fixture extent");
                assert!(declared <= remaining, "probe fixture byte bound");
                let file = fs::OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NOFOLLOW)
                    .open(&path)
                    .expect("open regular fixture without following a symlink");
                let opened = file.metadata().expect("opened fixture metadata");
                assert!(opened.is_file());
                assert_eq!(opened.len(), metadata.len(), "fixture changed before copy");
                let mut content = Vec::with_capacity(declared);
                (&file)
                    .take(metadata.len())
                    .read_to_end(&mut content)
                    .expect("bounded freeze fixture bytes");
                assert_eq!(content.len(), declared, "fixture changed during copy");
                assert_eq!(
                    file.metadata().expect("copied fixture metadata").len(),
                    metadata.len(),
                    "fixture changed during copy"
                );
                *bytes = bytes.checked_add(content.len()).expect("fixture size");
                assert!(*bytes <= MAX_BYTES, "probe fixture byte bound");
                entries.insert(path_string(&path), Bytes::from(content));
            }
        }
    }
    let mut entries = BTreeMap::new();
    visit(root, &mut entries, &mut 0, 0);
    FrozenInventory::new(entries)
}
