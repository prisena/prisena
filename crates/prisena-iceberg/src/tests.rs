use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use iceberg::io::FileIO;
use iceberg::spec::{
    DataContentType, DataFile, DataFileBuilder, DataFileFormat, Datum, Literal, ManifestFile,
    ManifestListWriter, ManifestWriterBuilder, NestedField, PartitionSpec, PrimitiveType, Schema,
    Struct, Transform, Type,
};
use serde_json::json;
use tempfile::TempDir;

use super::{
    IcebergCurrentLocalOpen, IcebergLocalOpen, IcebergLookupError, IcebergOpenError,
    IcebergOpenLimits, IcebergPageItem, IcebergPageKind, IcebergPageRequest,
    IcebergRetainedValueRequest, IcebergTable, validate_data_file_contract,
};

pub(crate) const SNAPSHOT_ID: i64 = 9_007_199_254_740_993;
const SEQUENCE_NUMBER: i64 = 9_007_199_254_740_995;

pub(crate) struct Fixture {
    _temp: TempDir,
    pub(crate) root: PathBuf,
    pub(crate) metadata: PathBuf,
    manifest_list: PathBuf,
    data_manifest: PathBuf,
    data_manifest_file: ManifestFile,
    delete_manifest_file: ManifestFile,
    active_data: PathBuf,
    active_delete: PathBuf,
}

pub(crate) struct V1Fixture {
    _temp: TempDir,
    pub(crate) root: PathBuf,
    pub(crate) metadata: PathBuf,
}

pub(crate) async fn official_style_v2_fixture() -> Fixture {
    let temp = TempDir::new().expect("temporary Iceberg fixture");
    let root = temp.path().join("table");
    let metadata_dir = root.join("metadata");
    let data_dir = root.join("data");
    fs::create_dir_all(&metadata_dir).expect("create metadata directory");
    fs::create_dir_all(&data_dir).expect("create data directory");

    let active_data = data_dir.join("rows.parquet");
    let active_delete = data_dir.join("equality-deletes.parquet");
    fs::write(&active_data, b"parquet-bytes").expect("seed active data bytes");
    fs::write(&active_delete, b"deletes").expect("seed active delete bytes");

    let schema = Arc::new(
        Schema::builder()
            .with_schema_id(7)
            .with_identifier_field_ids([1])
            .with_fields([
                Arc::new(NestedField::required(
                    1,
                    "id",
                    Type::Primitive(PrimitiveType::Long),
                )),
                Arc::new(NestedField::optional(
                    2,
                    "region",
                    Type::Primitive(PrimitiveType::String),
                )),
            ])
            .build()
            .expect("fixture schema"),
    );
    let partition_spec = PartitionSpec::builder(schema.clone())
        .with_spec_id(5)
        .add_partition_field("region", "region", Transform::Identity)
        .expect("fixture partition field")
        .build()
        .expect("fixture partition spec");
    let file_io = FileIO::new_with_fs();

    let data_manifest_path = metadata_dir.join("data-manifest.avro");
    let mut data_writer = ManifestWriterBuilder::new(
        file_io
            .new_output(path_string(&data_manifest_path))
            .expect("data manifest output"),
        Some(SNAPSHOT_ID),
        schema.clone(),
        partition_spec.clone(),
    )
    .build_v2_data();
    data_writer
        .add_file(
            DataFileBuilder::default()
                .content(DataContentType::Data)
                .file_path(path_string(&active_data))
                .file_format(DataFileFormat::Parquet)
                .partition(Struct::from_iter([Some(Literal::string("west"))]))
                .record_count(9_007_199_254_740_997)
                .file_size_in_bytes(fs::metadata(&active_data).unwrap().len())
                .value_counts([(1, 9_007_199_254_740_997)].into())
                .null_value_counts([(2, 0)].into())
                .split_offsets(Some(vec![4, 8]))
                .partition_spec_id(5)
                .build()
                .expect("active data file"),
            SEQUENCE_NUMBER,
        )
        .expect("add live data entry");
    data_writer
        .add_delete_file(
            DataFileBuilder::default()
                .content(DataContentType::Data)
                .file_path(path_string(&data_dir.join("expired.parquet")))
                .file_format(DataFileFormat::Parquet)
                .partition(Struct::from_iter([Some(Literal::string("east"))]))
                .record_count(4)
                .file_size_in_bytes(123)
                .partition_spec_id(5)
                .build()
                .expect("deleted-only data file"),
            2,
            Some(2),
        )
        .expect("add deleted entry");
    let data_manifest = data_writer
        .write_manifest_file()
        .await
        .expect("write data manifest");

    let delete_manifest_path = metadata_dir.join("delete-manifest.avro");
    let mut delete_writer = ManifestWriterBuilder::new(
        file_io
            .new_output(path_string(&delete_manifest_path))
            .expect("delete manifest output"),
        Some(SNAPSHOT_ID),
        schema.clone(),
        partition_spec,
    )
    .build_v2_deletes();
    delete_writer
        .add_file(
            DataFileBuilder::default()
                .content(DataContentType::EqualityDeletes)
                .file_path(path_string(&active_delete))
                .file_format(DataFileFormat::Parquet)
                .partition(Struct::from_iter([Some(Literal::string("west"))]))
                .record_count(2)
                .file_size_in_bytes(fs::metadata(&active_delete).unwrap().len())
                .equality_ids(Some(vec![1]))
                .partition_spec_id(5)
                .build()
                .expect("active equality-delete file"),
            SEQUENCE_NUMBER,
        )
        .expect("add equality-delete entry");
    let delete_manifest = delete_writer
        .write_manifest_file()
        .await
        .expect("write delete manifest");

    let manifest_list_path = metadata_dir.join("snapshot.avro");
    let output = file_io
        .new_output(path_string(&manifest_list_path))
        .expect("manifest list output")
        .writer()
        .await
        .expect("manifest list writer");
    let mut list_writer = ManifestListWriter::v2(output, SNAPSHOT_ID, None, SEQUENCE_NUMBER);
    list_writer
        .add_manifests([data_manifest.clone(), delete_manifest.clone()].into_iter())
        .expect("add manifests");
    list_writer.close().await.expect("write manifest list");

    let metadata = metadata_dir.join("00001.metadata.json");
    let metadata_json = json!({
        "format-version": 2,
        "table-uuid": "2fca6d88-3f5c-4c6e-93f7-57fa7f26ba93",
        "location": path_string(&root),
        "last-sequence-number": SEQUENCE_NUMBER,
        "last-updated-ms": 1720000000000_i64,
        "last-column-id": 2,
        "schemas": [{
            "type": "struct",
            "schema-id": 7,
            "fields": [
                {"id": 1, "name": "id", "required": true, "type": "long"},
                {"id": 2, "name": "region", "required": false, "type": "string"}
            ],
            "identifier-field-ids": [1]
        }],
        "current-schema-id": 7,
        "partition-specs": [
            {
                "spec-id": 5,
                "fields": [{
                    "source-id": 2,
                    "field-id": 1000,
                    "name": "region",
                    "transform": "identity"
                }]
            },
            {
                "spec-id": 6,
                "fields": [{
                    "source-id": 1,
                    "field-id": 1001,
                    "name": "id_bucket",
                    "transform": "bucket[16]"
                }]
            }
        ],
        "default-spec-id": 5,
        "last-partition-id": 1001,
        "properties": {},
        "current-snapshot-id": SNAPSHOT_ID,
        "snapshots": [{
            "snapshot-id": SNAPSHOT_ID,
            "parent-snapshot-id": null,
            "sequence-number": SEQUENCE_NUMBER,
            "timestamp-ms": 1720000000000_i64,
            "manifest-list": path_string(&manifest_list_path),
            "summary": {"operation": "append", "added-data-files": "1"},
            "schema-id": 7
        }],
        "snapshot-log": [{"timestamp-ms": 1720000000000_i64, "snapshot-id": SNAPSHOT_ID}],
        "metadata-log": [],
        "sort-orders": [
            {
                "order-id": 3,
                "fields": [{
                    "source-id": 1,
                    "transform": "identity",
                    "direction": "asc",
                    "null-order": "nulls-first"
                }]
            },
            {
                "order-id": 4,
                "fields": [{
                    "source-id": 2,
                    "transform": "identity",
                    "direction": "desc",
                    "null-order": "nulls-last"
                }]
            }
        ],
        "default-sort-order-id": 3,
        "refs": {"main": {"snapshot-id": SNAPSHOT_ID, "type": "branch"}}
    });
    fs::write(
        &metadata,
        serde_json::to_vec_pretty(&metadata_json).expect("serialize metadata fixture"),
    )
    .expect("write metadata fixture");

    Fixture {
        _temp: temp,
        root,
        metadata,
        manifest_list: manifest_list_path,
        data_manifest: data_manifest_path,
        data_manifest_file: data_manifest,
        delete_manifest_file: delete_manifest,
        active_data,
        active_delete,
    }
}

pub(crate) async fn official_style_v1_fixture() -> V1Fixture {
    let temp = TempDir::new().expect("temporary Iceberg v1 fixture");
    let root = temp.path().join("table");
    let metadata_dir = root.join("metadata");
    let data_dir = root.join("data");
    fs::create_dir_all(&metadata_dir).expect("create v1 metadata directory");
    fs::create_dir_all(&data_dir).expect("create v1 data directory");
    let active_data = data_dir.join("rows.parquet");
    fs::write(&active_data, b"parquet-bytes").expect("seed v1 active data bytes");

    let schema = Arc::new(
        Schema::builder()
            .with_schema_id(0)
            .with_fields([
                Arc::new(NestedField::required(
                    1,
                    "id",
                    Type::Primitive(PrimitiveType::Long),
                )),
                Arc::new(NestedField::optional(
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
                .file_path(path_string(&active_data))
                .file_format(DataFileFormat::Parquet)
                .partition(Struct::empty())
                .record_count(4)
                .file_size_in_bytes(fs::metadata(&active_data).unwrap().len())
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

    let metadata = metadata_dir.join("00001.metadata.json");
    fs::write(
        &metadata,
        serde_json::to_vec_pretty(&json!({
            "format-version": 1,
            "table-uuid": "f46fb7c6-d670-4b28-8d78-72306a6d9735",
            "location": path_string(&root),
            "last-updated-ms": 1_720_000_000_000_i64,
            "last-column-id": 2,
            "schema": {
                "type": "struct",
                "fields": [
                    {"id": 1, "name": "id", "required": true, "type": "long"},
                    {"id": 2, "name": "region", "required": false, "type": "string"}
                ]
            },
            "partition-spec": [],
            "properties": {},
            "current-snapshot-id": SNAPSHOT_ID,
            "snapshots": [{
                "snapshot-id": SNAPSHOT_ID,
                "timestamp-ms": 1_720_000_000_000_i64,
                "manifest-list": path_string(&manifest_list_path),
                "summary": {"operation": "append"}
            }],
            "snapshot-log": [{
                "timestamp-ms": 1_720_000_000_000_i64,
                "snapshot-id": SNAPSHOT_ID
            }],
            "metadata-log": []
        }))
        .expect("serialize v1 metadata"),
    )
    .expect("write v1 metadata");
    V1Fixture {
        _temp: temp,
        root,
        metadata,
    }
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

async fn rewrite_v2_manifest_list(fixture: &Fixture, manifests: Vec<ManifestFile>) {
    fs::remove_file(&fixture.manifest_list).expect("remove old manifest list");
    let output = FileIO::new_with_fs()
        .new_output(path_string(&fixture.manifest_list))
        .expect("replacement manifest-list output")
        .writer()
        .await
        .expect("replacement manifest-list writer");
    let mut writer = ManifestListWriter::v2(output, SNAPSHOT_ID, None, SEQUENCE_NUMBER);
    writer
        .add_manifests(manifests.into_iter())
        .expect("replacement manifest-list entries");
    writer.close().await.expect("replace manifest list");
}

fn fixture_schema() -> Arc<Schema> {
    Arc::new(
        Schema::builder()
            .with_schema_id(7)
            .with_identifier_field_ids([1])
            .with_fields([
                Arc::new(NestedField::required(
                    1,
                    "id",
                    Type::Primitive(PrimitiveType::Long),
                )),
                Arc::new(NestedField::optional(
                    2,
                    "region",
                    Type::Primitive(PrimitiveType::String),
                )),
            ])
            .build()
            .expect("fixture schema"),
    )
}

fn fixture_partition_spec(schema: Arc<Schema>) -> PartitionSpec {
    PartitionSpec::builder(schema)
        .with_spec_id(5)
        .add_partition_field("region", "region", Transform::Identity)
        .expect("fixture partition field")
        .build()
        .expect("fixture partition spec")
}

async fn write_conflicting_manifest(
    fixture: &Fixture,
    name: &str,
    content: DataContentType,
    format: DataFileFormat,
    record_count: u64,
) -> ManifestFile {
    let path = fixture.root.join("metadata").join(name);
    let schema = fixture_schema();
    let spec = fixture_partition_spec(schema.clone());
    let builder = ManifestWriterBuilder::new(
        FileIO::new_with_fs()
            .new_output(path_string(&path))
            .expect("conflicting Manifest output"),
        Some(SNAPSHOT_ID),
        schema,
        spec,
    );
    let file = DataFileBuilder::default()
        .content(content)
        .file_path(path_string(&fixture.active_data))
        .file_format(format)
        .partition(Struct::from_iter([Some(Literal::string("west"))]))
        .record_count(record_count)
        .file_size_in_bytes(fs::metadata(&fixture.active_data).unwrap().len())
        .equality_ids((content == DataContentType::EqualityDeletes).then_some(vec![1]))
        .partition_spec_id(5)
        .build()
        .expect("conflicting file declaration");
    if content == DataContentType::Data {
        let mut writer = builder.build_v2_data();
        writer
            .add_file(file, SEQUENCE_NUMBER)
            .expect("conflicting data entry");
        writer
            .write_manifest_file()
            .await
            .expect("write conflicting data Manifest")
    } else {
        let mut writer = builder.build_v2_deletes();
        writer
            .add_file(file, SEQUENCE_NUMBER)
            .expect("conflicting delete entry");
        writer
            .write_manifest_file()
            .await
            .expect("write conflicting delete Manifest")
    }
}

async fn write_single_manifest(
    fixture: &Fixture,
    name: &str,
    file: DataFile,
    deletes: bool,
) -> ManifestFile {
    let path = fixture.root.join("metadata").join(name);
    let schema = fixture_schema();
    let spec = fixture_partition_spec(schema.clone());
    let builder = ManifestWriterBuilder::new(
        FileIO::new_with_fs()
            .new_output(path_string(&path))
            .expect("single Manifest output"),
        Some(SNAPSHOT_ID),
        schema,
        spec,
    );
    if deletes {
        let mut writer = builder.build_v2_deletes();
        writer
            .add_file(file, SEQUENCE_NUMBER)
            .expect("single delete entry");
        writer
            .write_manifest_file()
            .await
            .expect("write single delete Manifest")
    } else {
        let mut writer = builder.build_v2_data();
        writer
            .add_file(file, SEQUENCE_NUMBER)
            .expect("single data entry");
        writer
            .write_manifest_file()
            .await
            .expect("write single data Manifest")
    }
}

fn fixture_data_file(fixture: &Fixture) -> DataFileBuilder {
    let mut builder = DataFileBuilder::default();
    builder
        .content(DataContentType::Data)
        .file_path(path_string(&fixture.active_data))
        .file_format(DataFileFormat::Parquet)
        .partition(Struct::from_iter([Some(Literal::string("west"))]))
        .record_count(9)
        .file_size_in_bytes(fs::metadata(&fixture.active_data).unwrap().len())
        .partition_spec_id(5);
    builder
}

#[tokio::test]
async fn opens_exact_snapshot_and_exposes_complete_native_account() {
    let fixture = official_style_v2_fixture().await;
    let table = IcebergTable::open_local(IcebergLocalOpen::new(
        &fixture.root,
        &fixture.metadata,
        SNAPSHOT_ID,
    ))
    .expect("open exact Iceberg snapshot");

    let overview = table.overview();
    assert_eq!(overview.format_version, 2);
    assert_eq!(overview.bound_snapshot.snapshot_id, SNAPSHOT_ID.to_string());
    assert_eq!(
        overview.bound_snapshot.sequence_number,
        SEQUENCE_NUMBER.to_string()
    );
    assert_eq!(
        overview.bound_snapshot.table_uuid,
        "2fca6d88-3f5c-4c6e-93f7-57fa7f26ba93"
    );
    assert_eq!(overview.manifest_occurrences, "2");
    assert_eq!(overview.manifest_artifacts, "2");
    assert_eq!(overview.manifest_entries, "3");
    assert_eq!(overview.file_identities, "3");
    assert_eq!(overview.active_data_files, "1");
    assert_eq!(overview.active_delete_files, "1");

    let root = table.revision_root();
    assert_eq!(root.selected_schema.schema_id, 7);
    assert_eq!(root.selected_schema.field_count, "2");
    assert_eq!(root.selected_schema.identifier_field_count, "1");
    assert_eq!(root.partition_spec_count, "2");
    assert_eq!(root.sort_order_count, "2");
    let schema_page = table
        .page(IcebergPageRequest {
            kind: IcebergPageKind::SchemaFields,
            parent_ref: None,
            offset: 0,
            limit: 1,
        })
        .expect("bounded schema page");
    assert_eq!(schema_page.total, "2");
    assert_eq!(schema_page.next_offset.as_deref(), Some("1"));
    assert!(matches!(
        &schema_page.items[0],
        IcebergPageItem::SchemaField(field) if field.field_id == 1 && field.identifier
    ));
    let partition_page = table
        .page(IcebergPageRequest {
            kind: IcebergPageKind::PartitionSpecs,
            parent_ref: None,
            offset: 0,
            limit: 10,
        })
        .expect("partition spec page");
    assert!(matches!(
        &partition_page.items[0],
        IcebergPageItem::PartitionSpec(spec) if spec.fields[0].transform == "identity"
    ));
    let sort_page = table
        .page(IcebergPageRequest {
            kind: IcebergPageKind::SortOrders,
            parent_ref: None,
            offset: 0,
            limit: 10,
        })
        .expect("sort order page");
    assert!(matches!(
        &sort_page.items[0],
        IcebergPageItem::SortOrder(order) if order.order_id == "3"
    ));
    let serialized = serde_json::to_string(&root).expect("serialize root");
    assert!(serialized.contains(&format!("\"{SNAPSHOT_ID}\"")));
    assert!(!serialized.contains(&format!(":{SNAPSHOT_ID}")));

    let artifacts = table
        .page(IcebergPageRequest {
            kind: IcebergPageKind::ManifestArtifacts,
            parent_ref: None,
            offset: 0,
            limit: 1,
        })
        .expect("first artifact page");
    assert_eq!(artifacts.total, "2");
    assert_eq!(artifacts.next_offset.as_deref(), Some("1"));
    let manifest_ref = match &artifacts.items[0] {
        IcebergPageItem::ManifestArtifact(item) => item.manifest_ref.clone(),
        other => panic!("unexpected page item: {other:?}"),
    };
    let entries = table
        .page(IcebergPageRequest {
            kind: IcebergPageKind::ManifestEntries,
            parent_ref: Some(manifest_ref),
            offset: 0,
            limit: 10,
        })
        .expect("manifest entry page");
    assert_eq!(entries.total, "2");
    assert!(entries.items.iter().any(|item| matches!(
        item,
        IcebergPageItem::ManifestEntry(entry)
            if entry.status == "added"
                && entry.record_count == "9007199254740997"
                && entry.sequence_number.as_deref() == Some("9007199254740995")
    )));

    let identities = table
        .page(IcebergPageRequest {
            kind: IcebergPageKind::FileIdentities,
            parent_ref: None,
            offset: 0,
            limit: 10,
        })
        .expect("file identity page");
    let refs = identities
        .items
        .iter()
        .filter_map(|item| match item {
            IcebergPageItem::FileIdentity(identity) => identity.file_ref.clone(),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(refs.len(), 2);
    let resolved = refs
        .iter()
        .map(|file_ref| table.resolve_member(file_ref).expect("resolve member"))
        .collect::<Vec<_>>();
    let canonical_data = fs::canonicalize(&fixture.active_data).unwrap();
    let canonical_delete = fs::canonicalize(&fixture.active_delete).unwrap();
    assert!(
        resolved
            .iter()
            .any(|member| member.canonical_path == canonical_data)
    );
    assert!(
        resolved
            .iter()
            .any(|member| member.canonical_path == canonical_delete)
    );

    let retained_page = table
        .page(IcebergPageRequest {
            kind: IcebergPageKind::RetainedValues,
            parent_ref: None,
            offset: 0,
            limit: 1,
        })
        .expect("retained value summary page");
    let raw_metadata_ref = match &retained_page.items[0] {
        IcebergPageItem::RetainedValue(value) => value.value_ref.clone(),
        other => panic!("unexpected retained item: {other:?}"),
    };
    let window = table
        .retained_value(IcebergRetainedValueRequest {
            value_ref: raw_metadata_ref,
            offset: 0,
            length: 32,
        })
        .expect("metadata window");
    assert_eq!(window.offset, "0");
    assert!(window.next_offset.is_some());
    assert_eq!(table.retained_audit().status, "agrees");
    let numeric = table
        .remeasure_retained_audit()
        .expect("numeric retained audit");
    assert!(numeric.agrees);
    assert_eq!(numeric.measured.manifest_entries, 3);
    assert_eq!(numeric.measured.schema_fields, 2);
    assert_eq!(numeric.measured.partition_specs, 2);
    assert_eq!(numeric.measured.partition_spec_fields, 2);
    assert_eq!(numeric.measured.sort_orders, 2);
    assert_eq!(numeric.measured.sort_fields, 2);
    assert_eq!(numeric.provider_paths, 5);
    assert!(numeric.retained_bytes > 0);
    let subjects = table.active_member_subjects().cloned().collect::<Vec<_>>();
    assert_eq!(subjects.len(), 2);
    assert!(subjects.iter().all(|subject| !subject.file_ref.is_empty()));
}

#[tokio::test]
async fn builds_one_exact_df54_provider_and_closes_its_read_inventory() {
    let fixture = official_style_v2_fixture().await;
    let table = IcebergTable::open_local(IcebergLocalOpen::new(
        &fixture.root,
        &fixture.metadata,
        SNAPSHOT_ID,
    ))
    .expect("open exact Iceberg snapshot");

    let provider = table
        .query_provider()
        .await
        .expect("build exact static-Snapshot provider");
    assert_eq!(provider.inventory().manifest_list_paths, 1);
    assert_eq!(provider.inventory().manifest_paths, 2);
    assert_eq!(provider.inventory().active_data_paths, 1);
    assert_eq!(provider.inventory().active_delete_paths, 1);
    assert_eq!(provider.inventory().planned_data_paths, 1);
    // This fixture deliberately gives the equality delete the same sequence as
    // the data file. It remains an active Snapshot member but cannot apply to
    // that data task, so provider association and membership stay distinct.
    assert_eq!(provider.inventory().planned_delete_paths, 0);
    assert_eq!(provider.inventory().planned_delete_associations, 0);
    assert_eq!(provider.inventory().unattached_active_delete_paths, 1);
    let audit = provider
        .validate_after_query()
        .await
        .expect("validate planning read audit");
    assert!(audit.read_operations >= 3);
    assert_eq!(audit.denied_unadmitted_reads, 0);
    assert_eq!(audit.denied_mutations, 0);
}

#[tokio::test]
async fn empty_snapshot_publishes_an_empty_account_and_provider_inventory() {
    let fixture = official_style_v2_fixture().await;
    rewrite_v2_manifest_list(&fixture, Vec::new()).await;

    let table = IcebergTable::open_local(IcebergLocalOpen::new(
        &fixture.root,
        &fixture.metadata,
        SNAPSHOT_ID,
    ))
    .expect("open exact empty Snapshot");
    let overview = table.overview();
    assert_eq!(overview.manifest_occurrences, "0");
    assert_eq!(overview.manifest_artifacts, "0");
    assert_eq!(overview.manifest_entries, "0");
    assert_eq!(overview.file_identities, "0");
    assert_eq!(overview.active_data_files, "0");
    assert_eq!(overview.active_delete_files, "0");

    let provider = table
        .query_provider()
        .await
        .expect("empty Snapshot has an exact static provider");
    assert_eq!(provider.inventory().planned_data_paths, 0);
    assert_eq!(provider.inventory().planned_delete_paths, 0);
    assert_eq!(provider.inventory().planned_delete_associations, 0);
}

#[tokio::test]
async fn repeated_manifest_occurrences_share_one_artifact_and_one_entry_set() {
    let fixture = official_style_v2_fixture().await;
    rewrite_v2_manifest_list(
        &fixture,
        vec![
            fixture.data_manifest_file.clone(),
            fixture.data_manifest_file.clone(),
            fixture.delete_manifest_file.clone(),
        ],
    )
    .await;

    let table = IcebergTable::open_local(IcebergLocalOpen::new(
        &fixture.root,
        &fixture.metadata,
        SNAPSHOT_ID,
    ))
    .expect("open repeated-Manifest Snapshot");
    assert_eq!(table.overview().manifest_occurrences, "3");
    assert_eq!(table.overview().manifest_artifacts, "2");
    assert_eq!(table.overview().manifest_entries, "3");

    let occurrences = table
        .page(IcebergPageRequest {
            kind: IcebergPageKind::ManifestOccurrences,
            parent_ref: None,
            offset: 0,
            limit: 10,
        })
        .expect("Manifest occurrence page");
    let manifest_refs = occurrences
        .items
        .iter()
        .map(|item| match item {
            IcebergPageItem::ManifestOccurrence(occurrence) => occurrence.manifest_ref.clone(),
            other => panic!("unexpected occurrence item: {other:?}"),
        })
        .collect::<Vec<_>>();
    assert_eq!(manifest_refs[0], manifest_refs[1]);
    assert_ne!(manifest_refs[1], manifest_refs[2]);
}

#[tokio::test]
async fn conflicting_repeated_manifest_contract_fails_closed() {
    let fixture = official_style_v2_fixture().await;
    let mut conflicting = fixture.data_manifest_file.clone();
    conflicting.sequence_number -= 1;
    rewrite_v2_manifest_list(
        &fixture,
        vec![fixture.data_manifest_file.clone(), conflicting],
    )
    .await;

    let error = IcebergTable::open_local(IcebergLocalOpen::new(
        fixture.root,
        fixture.metadata,
        SNAPSHOT_ID,
    ))
    .err()
    .expect("one Manifest path with conflicting sequence declarations must reject");
    assert!(matches!(error, IcebergOpenError::ManifestContract { .. }));
    assert!(
        error
            .to_string()
            .contains("conflicting manifest-list declarations")
    );
}

#[tokio::test]
async fn conflicting_metrics_for_one_file_identity_fail_closed() {
    let fixture = official_style_v2_fixture().await;
    let conflicting = write_conflicting_manifest(
        &fixture,
        "conflicting-metrics.avro",
        DataContentType::Data,
        DataFileFormat::Parquet,
        1,
    )
    .await;
    rewrite_v2_manifest_list(
        &fixture,
        vec![fixture.data_manifest_file.clone(), conflicting],
    )
    .await;

    let error = IcebergTable::open_local(IcebergLocalOpen::new(
        fixture.root,
        fixture.metadata,
        SNAPSHOT_ID,
    ))
    .err()
    .expect("one path with conflicting metrics must reject");
    assert!(matches!(
        error,
        IcebergOpenError::ConflictingIdentity { .. }
    ));
}

#[tokio::test]
async fn one_path_cannot_be_both_data_and_equality_delete_content() {
    let fixture = official_style_v2_fixture().await;
    let conflicting = write_conflicting_manifest(
        &fixture,
        "conflicting-content.avro",
        DataContentType::EqualityDeletes,
        DataFileFormat::Parquet,
        2,
    )
    .await;
    rewrite_v2_manifest_list(
        &fixture,
        vec![fixture.data_manifest_file.clone(), conflicting],
    )
    .await;

    let error = IcebergTable::open_local(IcebergLocalOpen::new(
        fixture.root,
        fixture.metadata,
        SNAPSHOT_ID,
    ))
    .err()
    .expect("one member path with conflicting content must reject");
    assert!(matches!(
        error,
        IcebergOpenError::ConflictingIdentity { .. }
    ));
}

#[tokio::test]
async fn null_and_nan_counts_cannot_exceed_their_declared_value_counts() {
    for (name, null_counts, nan_counts) in [
        ("null-count", [(1, 2_u64)].into(), Default::default()),
        ("nan-count", Default::default(), [(1, 2_u64)].into()),
        (
            "combined-null-nan-count",
            [(1, 60_u64)].into(),
            [(1, 50_u64)].into(),
        ),
    ] {
        let fixture = official_style_v2_fixture().await;
        let file = fixture_data_file(&fixture)
            .value_counts(
                [(
                    1,
                    if name == "combined-null-nan-count" {
                        100_u64
                    } else {
                        1_u64
                    },
                )]
                .into(),
            )
            .null_value_counts(null_counts)
            .nan_value_counts(nan_counts)
            .build()
            .expect("contradictory count fixture");
        let manifest =
            write_single_manifest(&fixture, &format!("{name}-manifest.avro"), file, false).await;
        rewrite_v2_manifest_list(&fixture, vec![manifest]).await;
        let error = IcebergTable::open_current_local(IcebergCurrentLocalOpen::new(
            fixture.root,
            fixture.metadata,
        ))
        .err()
        .expect("contradictory metric count must reject");
        assert!(matches!(error, IcebergOpenError::ManifestContract { .. }));
        assert!(error.to_string().contains("exceeds value count"));
    }
}

#[test]
fn combined_null_and_nan_count_overflow_fails_closed_in_memory() {
    let schema = fixture_schema();
    let file = DataFileBuilder::default()
        .content(DataContentType::Data)
        .file_path("memory://overflow.parquet".to_owned())
        .file_format(DataFileFormat::Parquet)
        .partition(Struct::from_iter([Some(Literal::string("west"))]))
        .record_count(1)
        .file_size_in_bytes(1)
        .value_counts([(1, u64::MAX)].into())
        .null_value_counts([(1, u64::MAX)].into())
        .nan_value_counts([(1, 1_u64)].into())
        .partition_spec_id(5)
        .build()
        .expect("in-memory overflowing metric fixture");

    let error = validate_data_file_contract(&file, &schema, &schema)
        .expect_err("combined metric overflow must reject");
    assert!(matches!(error, IcebergOpenError::ManifestContract { .. }));
    assert!(error.to_string().contains("overflows"));
}

#[tokio::test]
async fn split_offsets_must_be_nonnegative_strictly_increasing_and_inside_the_file() {
    for (name, offsets) in [
        ("negative", vec![-1]),
        ("duplicate", vec![4, 4]),
        ("descending", vec![8, 4]),
        ("at-eof", vec![b"parquet-bytes".len() as i64]),
    ] {
        let fixture = official_style_v2_fixture().await;
        let file = fixture_data_file(&fixture)
            .split_offsets(Some(offsets))
            .build()
            .expect("invalid split-offset fixture");
        let manifest = write_single_manifest(
            &fixture,
            &format!("{name}-split-manifest.avro"),
            file,
            false,
        )
        .await;
        rewrite_v2_manifest_list(&fixture, vec![manifest]).await;
        let error = IcebergTable::open_current_local(IcebergCurrentLocalOpen::new(
            fixture.root,
            fixture.metadata,
        ))
        .err()
        .expect("invalid split offsets must reject");
        assert!(matches!(error, IcebergOpenError::ManifestContract { .. }));
        assert!(error.to_string().contains("split offset"));
    }
}

#[tokio::test]
async fn equality_delete_ids_must_resolve_in_the_manifest_and_selected_schemas() {
    let fixture = official_style_v2_fixture().await;
    let file = DataFileBuilder::default()
        .content(DataContentType::EqualityDeletes)
        .file_path(path_string(&fixture.active_delete))
        .file_format(DataFileFormat::Parquet)
        .partition(Struct::from_iter([Some(Literal::string("west"))]))
        .record_count(1)
        .file_size_in_bytes(fs::metadata(&fixture.active_delete).unwrap().len())
        .equality_ids(Some(vec![999]))
        .partition_spec_id(5)
        .build()
        .expect("unresolved equality-id fixture");
    let manifest = write_single_manifest(&fixture, "unresolved-equality-id.avro", file, true).await;
    rewrite_v2_manifest_list(&fixture, vec![manifest]).await;

    let error = IcebergTable::open_current_local(IcebergCurrentLocalOpen::new(
        fixture.root,
        fixture.metadata,
    ))
    .err()
    .expect("unresolved equality ID must reject");
    assert!(matches!(error, IcebergOpenError::ManifestContract { .. }));
    assert!(error.to_string().contains("equality field ID 999"));
}

#[tokio::test]
async fn comparable_column_bounds_cannot_be_inverted() {
    let fixture = official_style_v2_fixture().await;
    let file = fixture_data_file(&fixture)
        .lower_bounds([(1, Datum::long(10))].into())
        .upper_bounds([(1, Datum::long(9))].into())
        .build()
        .expect("inverted bound fixture");
    let manifest = write_single_manifest(&fixture, "inverted-bounds.avro", file, false).await;
    rewrite_v2_manifest_list(&fixture, vec![manifest]).await;

    let error = IcebergTable::open_current_local(IcebergCurrentLocalOpen::new(
        fixture.root,
        fixture.metadata,
    ))
    .err()
    .expect("typed lower bound above upper bound must reject");
    assert!(matches!(error, IcebergOpenError::ManifestContract { .. }));
    assert!(
        error
            .to_string()
            .contains("lower bound exceeds upper bound")
    );
}

#[tokio::test]
async fn v1_provider_uses_the_cache_disabled_product_route() {
    let fixture = official_style_v1_fixture().await;
    let table = IcebergTable::open_local(IcebergLocalOpen::new(
        &fixture.root,
        &fixture.metadata,
        SNAPSHOT_ID,
    ))
    .expect("open exact v1 Snapshot");
    assert_eq!(table.overview().format_version, 1);
    let provider = table
        .query_provider()
        .await
        .expect("v1 product provider must avoid the upstream cache panic");
    assert_eq!(provider.inventory().planned_data_paths, 1);
    assert_eq!(provider.inventory().planned_delete_paths, 0);
}

#[tokio::test]
async fn rejects_manifest_source_drift_before_provider_publication() {
    let fixture = official_style_v2_fixture().await;
    let table = IcebergTable::open_local(IcebergLocalOpen::new(
        &fixture.root,
        &fixture.metadata,
        SNAPSHOT_ID,
    ))
    .expect("open exact Iceberg snapshot");
    fs::write(&fixture.data_manifest, b"changed after Open").expect("mutate source Manifest");

    let error = table
        .query_provider()
        .await
        .err()
        .expect("Manifest drift must reject provider publication");
    assert!(error.to_string().contains("source revision changed"));
}

#[tokio::test]
async fn native_current_open_selects_without_a_caller_snapshot_id() {
    let fixture = official_style_v2_fixture().await;
    let table = IcebergTable::open_current_local(IcebergCurrentLocalOpen::new(
        fixture.root,
        fixture.metadata,
    ))
    .expect("native current Open");
    assert_eq!(
        table.overview().bound_snapshot.snapshot_id,
        SNAPSHOT_ID.to_string()
    );
}

#[tokio::test]
async fn staged_native_selection_rejects_current_snapshot_drift_on_second_read() {
    let fixture = official_style_v2_fixture().await;
    let selection = IcebergTable::select_current_local(IcebergCurrentLocalOpen::new(
        &fixture.root,
        &fixture.metadata,
    ))
    .expect("select current Snapshot");
    assert_eq!(selection.selected_snapshot_id(), SNAPSHOT_ID);
    assert_eq!(selection.metadata_sha256().len(), 64);

    let mut metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(&fixture.metadata).unwrap()).unwrap();
    metadata["current-snapshot-id"] = json!(42);
    metadata["snapshots"][0]["snapshot-id"] = json!(42);
    metadata["snapshot-log"][0]["snapshot-id"] = json!(42);
    metadata["refs"]["main"]["snapshot-id"] = json!(42);
    fs::write(&fixture.metadata, serde_json::to_vec(&metadata).unwrap()).unwrap();

    let error = IcebergTable::open_selected_local(selection)
        .err()
        .expect("second-read Snapshot drift must reject");
    assert!(matches!(
        error,
        IcebergOpenError::SnapshotMismatch {
            expected: SNAPSHOT_ID,
            actual: 42
        }
    ));
}

#[tokio::test]
async fn refuses_snapshot_drift_instead_of_adopting_current() {
    let fixture = official_style_v2_fixture().await;
    let error = IcebergTable::open_local(IcebergLocalOpen::new(fixture.root, fixture.metadata, 7))
        .err()
        .expect("snapshot mismatch must reject");
    assert!(matches!(
        error,
        IcebergOpenError::SnapshotMismatch {
            expected: 7,
            actual: SNAPSHOT_ID
        }
    ));
}

#[tokio::test]
async fn rejects_v3_before_following_its_manifest_graph() {
    let fixture = official_style_v2_fixture().await;
    let mut metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(&fixture.metadata).unwrap()).unwrap();
    metadata["format-version"] = json!(3);
    metadata["next-row-id"] = json!(0);
    fs::write(&fixture.metadata, serde_json::to_vec(&metadata).unwrap()).unwrap();

    let error = IcebergTable::open_current_local(IcebergCurrentLocalOpen::new(
        fixture.root,
        fixture.metadata,
    ))
    .err()
    .expect("v3 must reject");
    assert!(matches!(error, IcebergOpenError::UnsupportedV3));
}

#[tokio::test]
async fn rejects_encrypted_v3_snapshot_and_v2_manifest_surfaces() {
    let fixture = official_style_v2_fixture().await;
    let mut metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(&fixture.metadata).unwrap()).unwrap();
    metadata["format-version"] = json!(3);
    metadata["next-row-id"] = json!(0);
    metadata["snapshots"][0]["key-id"] = json!("kms://key/1");
    metadata["snapshots"][0]["first-row-id"] = json!(0);
    metadata["snapshots"][0]["added-rows"] = json!(0);
    fs::write(&fixture.metadata, serde_json::to_vec(&metadata).unwrap()).unwrap();
    let error = IcebergTable::open_current_local(IcebergCurrentLocalOpen::new(
        &fixture.root,
        &fixture.metadata,
    ))
    .err()
    .expect("encrypted v3 Snapshot must reject before graph traversal");
    assert!(matches!(error, IcebergOpenError::UnsupportedV3));

    metadata["format-version"] = json!(2);
    metadata
        .as_object_mut()
        .expect("metadata object")
        .remove("next-row-id");
    for key in ["key-id", "first-row-id", "added-rows"] {
        metadata["snapshots"][0]
            .as_object_mut()
            .expect("Snapshot object")
            .remove(key);
    }
    fs::write(&fixture.metadata, serde_json::to_vec(&metadata).unwrap()).unwrap();
    let mut encrypted_manifest = fixture.data_manifest_file.clone();
    encrypted_manifest.key_metadata = Some(vec![1, 2, 3]);
    rewrite_v2_manifest_list(&fixture, vec![encrypted_manifest]).await;
    let error = IcebergTable::open_current_local(IcebergCurrentLocalOpen::new(
        fixture.root,
        fixture.metadata,
    ))
    .err()
    .expect("encrypted Manifest must reject");
    assert!(matches!(
        error,
        IcebergOpenError::EncryptionUnsupported { scope: "Manifest" }
    ));
}

#[tokio::test]
async fn rejects_active_puffin_member_before_query_admission() {
    let fixture = official_style_v2_fixture().await;
    let puffin = write_conflicting_manifest(
        &fixture,
        "puffin-data-manifest.avro",
        DataContentType::Data,
        DataFileFormat::Puffin,
        9_007_199_254_740_997,
    )
    .await;
    rewrite_v2_manifest_list(&fixture, vec![puffin]).await;

    let error = IcebergTable::open_current_local(IcebergCurrentLocalOpen::new(
        fixture.root,
        fixture.metadata,
    ))
    .err()
    .expect("Puffin member must remain a v3-only rejected surface");
    assert!(matches!(error, IcebergOpenError::ManifestContract { .. }));
    assert!(error.to_string().contains("Puffin"));
}

#[tokio::test]
async fn selected_schema_field_bound_fails_before_root_publication() {
    let fixture = official_style_v2_fixture().await;
    let mut request = IcebergCurrentLocalOpen::new(fixture.root, fixture.metadata);
    request.limits = IcebergOpenLimits {
        schema_fields: 1,
        ..IcebergOpenLimits::default()
    };
    let error = IcebergTable::open_current_local(request)
        .err()
        .expect("schema field bound must reject");
    assert!(matches!(
        error,
        IcebergOpenError::BoundExceeded {
            scope: "selected schema field count",
            observed: 2,
            limit: 1
        }
    ));
}

#[tokio::test]
async fn spec_and_sort_collection_limits_each_fail_closed() {
    let fixture = official_style_v2_fixture().await;
    let cases = [
        (
            IcebergOpenLimits {
                partition_specs: 1,
                ..IcebergOpenLimits::default()
            },
            "partition spec count",
        ),
        (
            IcebergOpenLimits {
                partition_spec_fields: 1,
                ..IcebergOpenLimits::default()
            },
            "partition spec field count",
        ),
        (
            IcebergOpenLimits {
                sort_orders: 1,
                ..IcebergOpenLimits::default()
            },
            "sort order count",
        ),
        (
            IcebergOpenLimits {
                sort_fields: 1,
                ..IcebergOpenLimits::default()
            },
            "sort field count",
        ),
    ];

    for (limits, expected_scope) in cases {
        let mut request = IcebergCurrentLocalOpen::new(&fixture.root, &fixture.metadata);
        request.limits = limits;
        let error = IcebergTable::open_current_local(request)
            .err()
            .expect("collection bound must reject");
        assert!(matches!(
            error,
            IcebergOpenError::BoundExceeded {
                scope,
                observed: 2,
                limit: 1
            } if scope == expected_scope
        ));
    }
}

#[tokio::test]
async fn byte_and_entry_scale_ceilings_fail_before_publication() {
    let fixture = official_style_v2_fixture().await;
    let metadata_bytes = fs::metadata(&fixture.metadata).unwrap().len();
    let manifest_list_bytes = fs::metadata(&fixture.manifest_list).unwrap().len();
    let data_manifest_bytes = fs::metadata(&fixture.data_manifest).unwrap().len();
    let delete_manifest_bytes =
        fs::metadata(fixture.root.join("metadata").join("delete-manifest.avro"))
            .unwrap()
            .len();
    let cases = [
        (
            IcebergOpenLimits {
                metadata_bytes: metadata_bytes - 1,
                ..IcebergOpenLimits::default()
            },
            "metadata JSON",
        ),
        (
            IcebergOpenLimits {
                manifest_list_bytes: manifest_list_bytes - 1,
                ..IcebergOpenLimits::default()
            },
            "manifest list",
        ),
        (
            IcebergOpenLimits {
                manifest_bytes_each: data_manifest_bytes - 1,
                ..IcebergOpenLimits::default()
            },
            "Manifest",
        ),
        (
            IcebergOpenLimits {
                manifest_bytes_each: data_manifest_bytes.max(delete_manifest_bytes),
                total_manifest_bytes: data_manifest_bytes + delete_manifest_bytes - 1,
                ..IcebergOpenLimits::default()
            },
            "total Manifest bytes",
        ),
        (
            IcebergOpenLimits {
                entry_count: 2,
                ..IcebergOpenLimits::default()
            },
            "Manifest entry count",
        ),
    ];

    for (limits, expected_scope) in cases {
        let mut request = IcebergLocalOpen::new(&fixture.root, &fixture.metadata, SNAPSHOT_ID);
        request.limits = limits;
        let error = IcebergTable::open_local(request)
            .err()
            .expect("scale ceiling must reject");
        assert!(
            matches!(error, IcebergOpenError::BoundExceeded { scope, .. } if scope == expected_scope),
            "unexpected error for {expected_scope}: {error}"
        );
    }
}

#[tokio::test]
async fn snapshot_summary_scale_ceiling_fails_closed() {
    let fixture = official_style_v2_fixture().await;
    let mut metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(&fixture.metadata).unwrap()).unwrap();
    metadata["snapshots"][0]["summary"]["changed-partition-count"] = json!("2");
    metadata["snapshots"][0]["summary"]["total-records"] = json!("9");
    fs::write(&fixture.metadata, serde_json::to_vec(&metadata).unwrap()).unwrap();
    let mut request = IcebergLocalOpen::new(fixture.root, fixture.metadata, SNAPSHOT_ID);
    request.limits = IcebergOpenLimits {
        snapshot_summary_entries: 1,
        ..IcebergOpenLimits::default()
    };

    let error = IcebergTable::open_local(request)
        .err()
        .expect("Snapshot summary ceiling must reject");
    assert!(matches!(
        error,
        IcebergOpenError::BoundExceeded {
            scope: "Snapshot summary entry count",
            observed: 3,
            limit: 1
        }
    ));
}

#[tokio::test]
async fn rejects_a_manifest_list_outside_the_authorized_root() {
    let fixture = official_style_v2_fixture().await;
    let outside = fixture
        .root
        .parent()
        .expect("fixture parent")
        .join("outside.avro");
    fs::write(&outside, b"not read").unwrap();
    let mut metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(&fixture.metadata).unwrap()).unwrap();
    metadata["snapshots"][0]["manifest-list"] = json!(path_string(&outside));
    fs::write(&fixture.metadata, serde_json::to_vec(&metadata).unwrap()).unwrap();

    let error = IcebergTable::open_local(IcebergLocalOpen::new(
        fixture.root,
        fixture.metadata,
        SNAPSHOT_ID,
    ))
    .err()
    .expect("out-of-authority manifest list must reject");
    assert!(matches!(
        error,
        IcebergOpenError::ReferencedLocation {
            scope: "manifest list",
            ..
        }
    ));
}

#[tokio::test]
async fn rejects_a_live_member_that_resolves_through_a_symlink_outside_authority() {
    use std::os::unix::fs::symlink;

    let fixture = official_style_v2_fixture().await;
    let outside = fixture
        .root
        .parent()
        .expect("fixture parent")
        .join("outside.parquet");
    fs::write(&outside, b"parquet-bytes").unwrap();
    fs::remove_file(&fixture.active_data).unwrap();
    symlink(&outside, &fixture.active_data).unwrap();

    let error = IcebergTable::open_local(IcebergLocalOpen::new(
        fixture.root,
        fixture.metadata,
        SNAPSHOT_ID,
    ))
    .err()
    .expect("out-of-authority live member must reject");
    assert!(matches!(
        error,
        IcebergOpenError::ReferencedLocation {
            scope: "live member file",
            ..
        }
    ));
}

#[tokio::test]
async fn rejects_member_drift_against_the_manifest_declared_size() {
    let fixture = official_style_v2_fixture().await;
    fs::write(&fixture.active_data, b"changed-after-manifest-capture").unwrap();

    let error = IcebergTable::open_local(IcebergLocalOpen::new(
        fixture.root,
        fixture.metadata,
        SNAPSHOT_ID,
    ))
    .err()
    .expect("member size drift must reject");
    assert!(matches!(error, IcebergOpenError::ManifestContract { .. }));
}

#[tokio::test]
async fn enforces_manifest_occurrence_capacity_before_publication() {
    let fixture = official_style_v2_fixture().await;
    let mut request = IcebergLocalOpen::new(fixture.root, fixture.metadata, SNAPSHOT_ID);
    request.limits = IcebergOpenLimits {
        manifest_count: 1,
        ..IcebergOpenLimits::default()
    };

    let error = IcebergTable::open_local(request)
        .err()
        .expect("manifest count bound must reject");
    assert!(matches!(
        error,
        IcebergOpenError::BoundExceeded {
            scope: "manifest occurrence count",
            observed: 2,
            limit: 1
        }
    ));
}

#[tokio::test]
async fn page_and_reference_interfaces_reject_cross_scope_inputs() {
    let fixture = official_style_v2_fixture().await;
    let table = IcebergTable::open_local(IcebergLocalOpen::new(
        fixture.root,
        fixture.metadata,
        SNAPSHOT_ID,
    ))
    .expect("open fixture");

    assert!(matches!(
        table.page(IcebergPageRequest {
            kind: IcebergPageKind::ManifestEntries,
            parent_ref: None,
            offset: 0,
            limit: 10,
        }),
        Err(IcebergLookupError::ParentRequired)
    ));
    assert!(matches!(
        table.resolve_member("/tmp/user-supplied.parquet"),
        Err(IcebergLookupError::UnknownReference)
    ));
    assert!(matches!(
        table.retained_value(IcebergRetainedValueRequest {
            value_ref: "stale".to_owned(),
            offset: 0,
            length: 16,
        }),
        Err(IcebergLookupError::UnknownReference)
    ));
}

#[test]
fn retained_big_integers_are_declared_as_decimal_strings() {
    let evidence = super::IcebergManifestOccurrence {
        occurrence_ref: "o".to_owned(),
        ordinal: "0".to_owned(),
        manifest_ref: "m".to_owned(),
        manifest_location: "file:///table/manifest.avro".to_owned(),
        manifest_length: SNAPSHOT_ID.to_string(),
        partition_spec_id: 0,
        content: "data".to_owned(),
        sequence_number: SEQUENCE_NUMBER.to_string(),
        min_sequence_number: SEQUENCE_NUMBER.to_string(),
        added_snapshot_id: SNAPSHOT_ID.to_string(),
        added_files_count: Some("1".to_owned()),
        existing_files_count: Some("0".to_owned()),
        deleted_files_count: Some("0".to_owned()),
        added_rows_count: Some(SNAPSHOT_ID.to_string()),
        existing_rows_count: Some("0".to_owned()),
        deleted_rows_count: Some("0".to_owned()),
        partitions: Vec::new(),
    };
    let json = serde_json::to_string(&evidence).expect("serialize occurrence");
    assert!(json.contains("\"manifestLength\":\"9007199254740993\""));
    assert!(json.contains("\"sequenceNumber\":\"9007199254740995\""));
    assert!(!json.contains(":9007199254740993"));
}
