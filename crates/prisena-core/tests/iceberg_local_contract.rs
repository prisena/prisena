use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow_array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema as ArrowSchema};
use iceberg::io::FileIO;
use iceberg::spec::{
    DataContentType, DataFileBuilder, DataFileFormat, Literal, ManifestListWriter,
    ManifestWriterBuilder, NestedField, PartitionSpec, PrimitiveType, Schema, Struct, Transform,
    Type,
};
use parquet::arrow::{ArrowWriter, PARQUET_FIELD_ID_META_KEY};
use prisena_core::iceberg_table::{IcebergAccountPageKind, IcebergAccountPageRequest};
use prisena_core::parquet_inspection::ParquetPreviewScope;
use prisena_core::workspace_root::WorkspaceActivationMode;
use prisena_core::{FileOverview, Workbench};
use serde_json::json;
use tempfile::TempDir;

const SNAPSHOT_ID: i64 = 9_007_199_254_740_993;
const SEQUENCE_NUMBER: i64 = 9_007_199_254_740_995;

struct Fixture {
    _temp: TempDir,
    root: PathBuf,
    metadata: PathBuf,
    active_data: PathBuf,
}

#[tokio::test]
async fn explicit_metadata_open_publishes_pages_leaf_reads_and_nonparquet_query_gate() {
    let fixture = fixture().await;
    let state = Workbench::default();
    let overview = prisena_core::open_iceberg_metadata_json(
        &state,
        fixture.root.clone(),
        fixture.metadata.clone(),
    )
    .await
    .expect("explicit Iceberg metadata Open");
    let session_id = overview.session_id().to_owned();
    let wire = serde_json::to_value(&overview).expect("overview wire");
    assert_eq!(wire["targetKind"], "icebergTable");
    assert_eq!(wire["boundSnapshot"]["snapshotId"], SNAPSHOT_ID.to_string());
    assert_eq!(wire["query"]["status"], "disabled");
    assert_eq!(wire["query"]["code"], "icebergNonParquetQueryUnsupported");

    let root = prisena_core::get_iceberg_revision_account(&state, session_id.clone())
        .await
        .expect("retained revision root");
    assert_eq!(root.bound_snapshot.snapshot_id, SNAPSHOT_ID.to_string());
    let identities = prisena_core::get_iceberg_account_page(
        &state,
        session_id.clone(),
        IcebergAccountPageRequest {
            kind: IcebergAccountPageKind::FileIdentities,
            parent_ref: None,
            offset: 0,
            limit: 100,
        },
    )
    .await
    .expect("retained file identities");
    let file_references = identities
        .items
        .iter()
        .filter_map(|item| match item {
            prisena_iceberg::IcebergPageItem::FileIdentity(identity) => identity
                .file_ref
                .clone()
                .map(|reference| (identity.file_format.clone(), reference)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        file_references.len(),
        4,
        "Parquet/ORC/Avro data and equality-delete members"
    );
    let parquet_reference = file_references
        .iter()
        .find(|(format, _)| format.eq_ignore_ascii_case("parquet"))
        .unwrap()
        .1
        .clone();
    let orc_reference = file_references
        .iter()
        .find(|(format, _)| format.eq_ignore_ascii_case("orc"))
        .unwrap()
        .1
        .clone();
    let avro_reference = file_references
        .iter()
        .find(|(format, _)| format.eq_ignore_ascii_case("avro"))
        .unwrap()
        .1
        .clone();

    let rows = prisena_core::get_row_groups(
        &state,
        session_id.clone(),
        Some(parquet_reference.clone()),
        0,
        10,
    )
    .await
    .expect("Iceberg Parquet leaf structure");
    assert!(rows.total > 0);
    let preview = prisena_core::preview_parquet_data(
        &state,
        session_id.clone(),
        Some(parquet_reference.clone()),
        ParquetPreviewScope::File,
        0,
        2,
    )
    .await
    .expect("Iceberg physical member Preview");
    assert!(serde_json::to_value(preview).unwrap()["rows"].is_array());
    assert!(
        serde_json::to_value(
            prisena_core::preview_orc_data(&state, session_id.clone(), Some(orc_reference), 0, 2,)
                .await
                .expect("Iceberg ORC member Preview")
        )
        .unwrap()["rows"]
            .is_array()
    );
    assert!(
        serde_json::to_value(
            prisena_core::preview_avro_data(
                &state,
                session_id.clone(),
                Some(avro_reference),
                0,
                2,
            )
            .await
            .expect("Iceberg Avro member Preview")
        )
        .unwrap()["rows"]
            .is_array()
    );

    let child = prepared_member_open(&state, session_id.clone(), parquet_reference)
        .await
        .expect("member as independent Target");
    assert!(matches!(child, FileOverview::ParquetFile { .. }));
    let child_session_id = child.session_id().to_owned();

    let error =
        match prisena_core::run_query(&state, &session_id, "SELECT * FROM data".to_owned(), 10)
            .await
        {
            Ok(_) => panic!("non-Parquet Query must not create a Run"),
            Err(error) => error,
        };
    assert!(error.contains("active ORC member"), "{error}");
    let first_successful_run = prisena_core::run_query(
        &state,
        &child_session_id,
        "SELECT * FROM data LIMIT 1".to_owned(),
        1,
    )
    .await
    .expect("standalone member Run after the gated table Query");
    let run_wire = serde_json::to_value(first_successful_run).unwrap();
    assert_eq!(
        run_wire["runId"].as_str().unwrap().rsplit('-').next(),
        Some("1"),
        "the non-Parquet Iceberg Query must not allocate a Run identity"
    );
    assert!(
        prisena_core::get_iceberg_account_page(
            &state,
            session_id,
            IcebergAccountPageRequest {
                kind: IcebergAccountPageKind::FileIdentities,
                parent_ref: None,
                offset: 0,
                limit: 100,
            },
        )
        .await
        .is_ok()
    );
}

#[tokio::test]
async fn parquet_only_snapshot_runs_exact_query_and_rejects_later_member_drift() {
    let fixture = fixture_with_native_members(false).await;
    let state = Workbench::default();
    let overview = prisena_core::open_iceberg_metadata_json(
        &state,
        fixture.root.clone(),
        fixture.metadata.clone(),
    )
    .await
    .expect("queryable Iceberg metadata Open");
    let session_id = overview.session_id().to_owned();
    let wire = serde_json::to_value(&overview).expect("overview wire");
    assert_eq!(wire["query"]["status"], "available");
    assert_eq!(
        wire["query"]["providerRevision"],
        "1203f2c43166fbc3c0b28114aaec8a927e2a706e"
    );
    assert_eq!(wire["query"]["workspaceDatafusion"], "54.1.0");
    assert_eq!(wire["query"]["exactSnapshot"], true);
    assert_eq!(wire["query"]["positionDeletes"], true);
    assert_eq!(wire["query"]["equalityDeletes"], true);

    let result = prisena_core::run_query(
        &state,
        &session_id,
        "SELECT id FROM data ORDER BY id".to_owned(),
        10,
    )
    .await
    .expect("exact Snapshot Query");
    let result_wire = serde_json::to_value(result).expect("Run wire");
    assert_eq!(
        result_wire["runId"].as_str().unwrap().rsplit('-').next(),
        Some("1")
    );
    assert_eq!(result_wire["targetBinding"]["targetKind"], "icebergTable");
    assert_eq!(
        result_wire["targetBinding"]["snapshotId"],
        SNAPSHOT_ID.to_string()
    );
    assert_eq!(result_wire["totalRows"], 3);
    assert_eq!(result_wire["rows"], json!([["1"], ["2"], ["4"]]));

    let mut bytes = fs::read(&fixture.active_data).expect("read active data");
    bytes.push(0);
    fs::write(&fixture.active_data, bytes).expect("rewrite active data after Open");
    let error =
        match prisena_core::run_query(&state, &session_id, "SELECT id FROM data".to_owned(), 10)
            .await
        {
            Ok(_) => panic!("member stamp drift must reject a later Query"),
            Err(error) => error,
        };
    assert!(error.contains("changed after it was opened"), "{error}");
}

#[tokio::test]
async fn workspace_recognizes_only_the_explicit_json_and_open_latest_reuses_it() {
    let fixture = fixture().await;
    fs::write(
        fixture.root.join("metadata/99999.metadata.json"),
        b"{\"not\":\"iceberg metadata\"}",
    )
    .unwrap();
    let state = Workbench::default();
    let workspace = prisena_core::open_local_workspace_root(&state, fixture.root.clone())
        .await
        .expect("Workspace Root");
    let root_id = workspace.root().unwrap().root_id.clone();
    let metadata_directory =
        prisena_core::list_workspace_entries(&state, root_id.clone(), None, None, Some(100))
            .await
            .expect("root listing");
    let root_wire = serde_json::to_value(&metadata_directory).unwrap();
    let metadata_entry_id = root_wire["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == "metadata")
        .unwrap()["entryId"]
        .as_str()
        .unwrap()
        .to_owned();
    let metadata_page = prisena_core::list_workspace_entries(
        &state,
        root_id.clone(),
        Some(metadata_entry_id),
        None,
        Some(100),
    )
    .await
    .expect("metadata listing");
    let generation = serde_json::to_value(&metadata_page).unwrap()["generation"]
        .as_u64()
        .unwrap();
    let recognition =
        prisena_core::recognize_workspace_entries(&state, root_id.clone(), generation, Some(64))
            .await
            .expect("metadata recognition");
    let recognition_wire = serde_json::to_value(&recognition).unwrap();
    let candidate = recognition_wire["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["recognition"]["targetKind"] == "iceberg")
        .expect("exact metadata JSON candidate");
    assert_eq!(candidate["name"], "00001.metadata.json");
    let entry_id = candidate["entryId"].as_str().unwrap().to_owned();
    let activation = prisena_core::activate_workspace_entry(
        &state,
        root_id,
        entry_id,
        WorkspaceActivationMode::FocusOrOpen,
    )
    .await
    .expect("opaque Iceberg activation");
    let activation_wire = serde_json::to_value(&activation).unwrap();
    let session_id = activation_wire["overview"]["sessionId"]
        .as_str()
        .unwrap()
        .to_owned();
    let reopened = prisena_core::open_latest_revision(&state, &session_id)
        .await
        .expect("same metadata JSON Open Latest");
    assert_eq!(
        reopened.source_path(),
        fs::canonicalize(&fixture.metadata)
            .unwrap()
            .to_string_lossy(),
    );
    assert_eq!(
        serde_json::to_value(reopened).unwrap()["boundSnapshot"]["snapshotId"],
        SNAPSHOT_ID.to_string(),
    );
}

async fn fixture() -> Fixture {
    fixture_with_native_members(true).await
}

async fn fixture_with_native_members(include_native_members: bool) -> Fixture {
    let temp = TempDir::new().expect("temporary Iceberg fixture");
    let root = temp.path().join("table");
    let metadata_dir = root.join("metadata");
    let data_dir = root.join("data");
    fs::create_dir_all(&metadata_dir).unwrap();
    fs::create_dir_all(&data_dir).unwrap();
    let active_data = data_dir.join("rows.parquet");
    let active_delete = data_dir.join("equality-deletes.parquet");
    let active_orc = data_dir.join("rows.orc");
    let active_avro = data_dir.join("rows.avro");
    write_data_parquet(&active_data);
    write_equality_delete_parquet(&active_delete);
    if include_native_members {
        fs::copy(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
                "../../test-data/paimon/orc_append/bucket-0/data-c6910f02-789c-4d3c-98c7-426799cf1fec-0.orc",
            ),
            &active_orc,
        )
        .unwrap();
        fs::copy(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
                "../../test-data/paimon/avro_append/bucket-0/data-ef6143ad-99dc-4ef7-8f95-f1ed267a379a-0.avro",
            ),
            &active_avro,
        )
        .unwrap();
    }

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
            .unwrap(),
    );
    let partition_spec = PartitionSpec::builder(schema.clone())
        .with_spec_id(5)
        .add_partition_field("region", "region", Transform::Identity)
        .unwrap()
        .build()
        .unwrap();
    let file_io = FileIO::new_with_fs();
    let data_manifest_path = metadata_dir.join("data-manifest.avro");
    let mut data_writer = ManifestWriterBuilder::new(
        file_io
            .new_output(path_string(&data_manifest_path))
            .unwrap(),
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
                .record_count(4)
                .file_size_in_bytes(fs::metadata(&active_data).unwrap().len())
                .partition_spec_id(5)
                .build()
                .unwrap(),
            SEQUENCE_NUMBER - 1,
        )
        .unwrap();
    if include_native_members {
        for (path, format) in [
            (&active_orc, DataFileFormat::Orc),
            (&active_avro, DataFileFormat::Avro),
        ] {
            data_writer
                .add_file(
                    DataFileBuilder::default()
                        .content(DataContentType::Data)
                        .file_path(path_string(path))
                        .file_format(format)
                        .partition(Struct::from_iter([Some(Literal::string("west"))]))
                        .record_count(3)
                        .file_size_in_bytes(fs::metadata(path).unwrap().len())
                        .partition_spec_id(5)
                        .build()
                        .unwrap(),
                    SEQUENCE_NUMBER - 1,
                )
                .unwrap();
        }
    }
    let data_manifest = data_writer.write_manifest_file().await.unwrap();

    let delete_manifest_path = metadata_dir.join("delete-manifest.avro");
    let mut delete_writer = ManifestWriterBuilder::new(
        file_io
            .new_output(path_string(&delete_manifest_path))
            .unwrap(),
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
                .record_count(1)
                .file_size_in_bytes(fs::metadata(&active_delete).unwrap().len())
                .equality_ids(Some(vec![1]))
                .partition_spec_id(5)
                .build()
                .unwrap(),
            SEQUENCE_NUMBER,
        )
        .unwrap();
    let delete_manifest = delete_writer.write_manifest_file().await.unwrap();

    let manifest_list_path = metadata_dir.join("snapshot.avro");
    let output = file_io
        .new_output(path_string(&manifest_list_path))
        .unwrap()
        .writer()
        .await
        .unwrap();
    let mut list_writer = ManifestListWriter::v2(output, SNAPSHOT_ID, None, SEQUENCE_NUMBER);
    list_writer
        .add_manifests([data_manifest, delete_manifest].into_iter())
        .unwrap();
    list_writer.close().await.unwrap();

    let metadata = metadata_dir.join("00001.metadata.json");
    let metadata_json = json!({
        "format-version": 2,
        "table-uuid": "2fca6d88-3f5c-4c6e-93f7-57fa7f26ba93",
        "location": path_string(&root),
        "last-sequence-number": SEQUENCE_NUMBER,
        "last-updated-ms": 1720000000000_i64,
        "last-column-id": 2,
        "schemas": [{
            "type": "struct", "schema-id": 7,
            "fields": [
                {"id": 1, "name": "id", "required": true, "type": "long"},
                {"id": 2, "name": "region", "required": false, "type": "string"}
            ],
            "identifier-field-ids": [1]
        }],
        "current-schema-id": 7,
        "partition-specs": [{"spec-id": 5, "fields": [{
            "source-id": 2, "field-id": 1000, "name": "region", "transform": "identity"
        }]}],
        "default-spec-id": 5,
        "last-partition-id": 1000,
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
        "sort-orders": [{"order-id": 3, "fields": [{
            "source-id": 1, "transform": "identity", "direction": "asc", "null-order": "nulls-first"
        }]}],
        "default-sort-order-id": 3,
        "refs": {"main": {"snapshot-id": SNAPSHOT_ID, "type": "branch"}}
    });
    fs::write(
        &metadata,
        serde_json::to_vec_pretty(&metadata_json).unwrap(),
    )
    .unwrap();
    Fixture {
        _temp: temp,
        root,
        metadata,
        active_data,
    }
}

fn write_data_parquet(path: &Path) {
    let schema = Arc::new(ArrowSchema::new(vec![
        field_with_id("id", DataType::Int64, 1),
        field_with_id("region", DataType::Utf8, 2),
    ]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(Int64Array::from(vec![1, 2, 3, 4])) as ArrayRef,
            Arc::new(StringArray::from(vec!["west", "west", "west", "west"])) as ArrayRef,
        ],
    )
    .unwrap();
    write_parquet(path, schema, &batch);
}

fn write_equality_delete_parquet(path: &Path) {
    let schema = Arc::new(ArrowSchema::new(vec![field_with_id(
        "id",
        DataType::Int64,
        1,
    )]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![Arc::new(Int64Array::from(vec![3])) as ArrayRef],
    )
    .unwrap();
    write_parquet(path, schema, &batch);
}

fn write_parquet(path: &Path, schema: Arc<ArrowSchema>, batch: &RecordBatch) {
    let mut writer = ArrowWriter::try_new(File::create(path).unwrap(), schema, None).unwrap();
    writer.write(batch).unwrap();
    writer.close().unwrap();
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

async fn prepared_member_open(
    state: &prisena_core::Workbench,
    session_id: String,
    reference: String,
) -> prisena_core::CommandResult<prisena_core::FileOverview> {
    let prepared = prisena_core::prepare_member_open(state, &session_id, &reference).await?;
    let request = prisena_core::new_open_request(state, None)?;
    prisena_core::open_prepared_member(state, prepared, request, None).await
}
