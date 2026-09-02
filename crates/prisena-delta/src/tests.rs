use std::collections::{BTreeSet, HashMap};
use std::error::Error;
use std::fs;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use datafusion::arrow::array::{
    ArrayRef, Int32Array, Int64Array, StringArray, StructArray, UInt64Array,
};
use datafusion::arrow::compute::concat_batches;
use datafusion::arrow::datatypes::{DataType, Field, Fields, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::physical_plan::collect;
use datafusion::prelude::SessionContext;
use deltalake::operations::write::SchemaMode;
use deltalake::parquet::arrow::ArrowWriter;
use deltalake::parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use deltalake::protocol::SaveMode;
use serde_json::{Value, json};
use tempfile::TempDir;
use url::Url;

use super::*;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

const DV_FIXTURE: &str = "table-with-dv-small";
const MAPPING_FIXTURE: &str = "table_with_column_mapping";
const CHECKPOINT_FIXTURE: &str = "simple_table_with_checkpoint";
const CDF_FIXTURE: &str = "simple_table_with_cdc";
const V2_CHECKPOINT_FIXTURE: &str = "checkpoint-v2-table";

fn fixture_source(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/delta")
        .join(name)
}

fn copy_fixture(name: &str) -> TempDir {
    let temp = tempfile::tempdir().unwrap();
    copy_directory(&fixture_source(name), temp.path());
    temp
}

fn copy_directory(source: &Path, destination: &Path) {
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let target = destination.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            fs::create_dir(&target).unwrap();
            copy_directory(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn mutate_json_actions(path: &Path, mutator: impl Fn(&mut Value)) {
    let input = fs::read_to_string(path).unwrap();
    let mut output = String::new();
    for line in input.lines() {
        let mut action: Value = serde_json::from_str(line).unwrap();
        mutator(&mut action);
        output.push_str(&serde_json::to_string(&action).unwrap());
        output.push('\n');
    }
    fs::write(path, output).unwrap();
}

fn append_action(path: &Path, action: &Value) {
    let mut text = fs::read_to_string(path).unwrap();
    text.push_str(&serde_json::to_string(action).unwrap());
    text.push('\n');
    fs::write(path, text).unwrap();
}

fn first_action(path: &Path, key: &str) -> Value {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|action| action.get(key).is_some())
        .unwrap()
}

fn split_classic_checkpoint_into_two_parts(root: &Path, version: u64) -> TestResult {
    let log = root.join("_delta_log");
    let classic = log.join(format!("{version:020}.checkpoint.parquet"));
    let reader = ParquetRecordBatchReaderBuilder::try_new(File::open(&classic)?)?.build()?;
    let batches = reader.collect::<Result<Vec<_>, _>>()?;
    let schema = batches.first().expect("checkpoint has rows").schema();
    let batch = concat_batches(&schema, &batches)?;
    let split = batch.num_rows() / 2;
    for (part, slice) in [
        (1_u64, batch.slice(0, split)),
        (2_u64, batch.slice(split, batch.num_rows() - split)),
    ] {
        let path = log.join(format!(
            "{version:020}.checkpoint.{part:010}.{:010}.parquet",
            2
        ));
        let mut writer = ArrowWriter::try_new(File::create(path)?, schema.clone(), None)?;
        writer.write(&slice)?;
        writer.close()?;
    }
    fs::remove_file(classic)?;
    fs::write(
        log.join("_last_checkpoint"),
        serde_json::to_vec(&json!({
            "version": version,
            "size": batch.num_rows(),
            "parts": 2
        }))?,
    )?;
    Ok(())
}

fn field_id(value: i32) -> HashMap<String, String> {
    HashMap::from([("PARQUET:field_id".to_owned(), value.to_string())])
}

fn write_id_nested_mapping_table(root: &Path) -> TestResult {
    fs::create_dir(root.join("_delta_log"))?;
    let profile_fields = Fields::from(vec![
        Field::new("col-name", DataType::Utf8, true).with_metadata(field_id(3)),
    ]);
    let profile = StructArray::new(
        profile_fields.clone(),
        vec![Arc::new(StringArray::from(vec!["Ada", "Lin"])) as ArrayRef],
        None,
    );
    let schema = Arc::new(Schema::new(vec![
        Field::new("col-id", DataType::Int32, false).with_metadata(field_id(1)),
        Field::new("col-profile", DataType::Struct(profile_fields), true)
            .with_metadata(field_id(2)),
    ]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(Int32Array::from(vec![1, 2])) as ArrayRef,
            Arc::new(profile) as ArrayRef,
        ],
    )?;
    let data_path = root.join("id-nested.parquet");
    let mut writer = ArrowWriter::try_new(File::create(&data_path)?, schema, None)?;
    writer.write(&batch)?;
    writer.close()?;
    let bytes = fs::metadata(&data_path)?.len();
    let schema_string = serde_json::to_string(&json!({
        "type": "struct",
        "fields": [
            {
                "name": "id",
                "type": "integer",
                "nullable": false,
                "metadata": {
                    "delta.columnMapping.id": 1,
                    "delta.columnMapping.physicalName": "col-id"
                }
            },
            {
                "name": "profile",
                "type": {
                    "type": "struct",
                    "fields": [{
                        "name": "name",
                        "type": "string",
                        "nullable": true,
                        "metadata": {
                            "delta.columnMapping.id": 3,
                            "delta.columnMapping.physicalName": "col-name"
                        }
                    }]
                },
                "nullable": true,
                "metadata": {
                    "delta.columnMapping.id": 2,
                    "delta.columnMapping.physicalName": "col-profile"
                }
            }
        ]
    }))?;
    let actions = [
        json!({"protocol": {"minReaderVersion": 2, "minWriterVersion": 5}}),
        json!({"metaData": {
            "id": "e686ef5a-1c47-4e6b-85c6-7dfa46a97f4a",
            "format": {"provider": "parquet", "options": {}},
            "schemaString": schema_string,
            "partitionColumns": [],
            "configuration": {
                "delta.columnMapping.mode": "id",
                "delta.columnMapping.maxColumnId": "3"
            },
            "createdTime": 1
        }}),
        json!({"add": {
            "path": "id-nested.parquet",
            "partitionValues": {},
            "size": bytes,
            "modificationTime": 1,
            "dataChange": true,
            "stats": "{\"numRecords\":2}"
        }}),
    ];
    let mut log = actions
        .into_iter()
        .map(|action| serde_json::to_string(&action))
        .collect::<Result<Vec<_>, _>>()?
        .join("\n");
    log.push('\n');
    fs::write(root.join("_delta_log/00000000000000000000.json"), log)?;
    Ok(())
}

fn scalar_i64(batches: &[datafusion::arrow::record_batch::RecordBatch]) -> i64 {
    batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap()
        .value(0)
}

async fn query_scalar(table: &DeltaBoundTable, sql: &str) -> TestResult<i64> {
    let provider = table.provider().await?;
    assert!(
        provider
            .downcast_ref::<deltalake::delta_datafusion::DeltaScanNext>()
            .is_some()
    );
    let context = SessionContext::new();
    context.register_table("data", provider)?;
    let batches = context.sql(sql).await?.collect().await?;
    Ok(scalar_i64(&batches))
}

#[tokio::test]
async fn native_cdf_leaf_executes_official_change_rows_without_replacing_data() -> TestResult {
    let fixture = copy_fixture(CDF_FIXTURE);
    let table = open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 2)).await?;

    let qualification = table.cdf_qualification();
    assert_eq!(qualification.status, DeltaCapabilityStatus::Available);
    assert_eq!(
        qualification
            .minimum_version
            .as_ref()
            .map(DeltaDecimal::as_str),
        Some("0")
    );
    assert_eq!(
        qualification
            .maximum_version
            .as_ref()
            .map(DeltaDecimal::as_str),
        Some("2")
    );
    assert!(!qualification.registered_as_default_table);
    assert_eq!(
        table.root().capabilities.change_data_feed,
        DeltaCapabilityStatus::Available
    );

    let context = SessionContext::new();
    let plan = table.cdf_plan(&context, DeltaCdfRequest::new(0, 2)).await?;
    let batches = collect(plan, context.task_ctx()).await?;
    let mut rows = Vec::new();
    for batch in &batches {
        let names = batch
            .column_by_name("name")
            .expect("official fixture has name")
            .as_any()
            .downcast_ref::<StringArray>()
            .expect("name is Utf8");
        let changes = batch
            .column_by_name("_change_type")
            .expect("CDF exposes change type")
            .as_any()
            .downcast_ref::<StringArray>()
            .expect("change type is Utf8");
        let versions = batch
            .column_by_name("_commit_version")
            .expect("CDF exposes commit version")
            .as_any()
            .downcast_ref::<UInt64Array>()
            .expect("commit version is UInt64");
        for row in 0..batch.num_rows() {
            rows.push((
                names.value(row).to_owned(),
                changes.value(row).to_owned(),
                versions.value(row),
            ));
        }
    }
    rows.sort();
    assert_eq!(
        rows,
        vec![
            ("Mario".to_owned(), "insert".to_owned(), 1),
            ("Mario".to_owned(), "update_preimage".to_owned(), 2),
            ("Mino".to_owned(), "update_postimage".to_owned(), 2),
        ]
    );

    assert_eq!(
        query_scalar(&table, "SELECT COUNT(*) FROM data").await?,
        1,
        "the fixed data table remains the bound current snapshot"
    );
    assert!(matches!(
        table.cdf_plan(&context, DeltaCdfRequest::new(1, 2)).await,
        Err(DeltaCdfError::UnsupportedStart { .. })
    ));
    assert!(matches!(
        table.cdf_plan(&context, DeltaCdfRequest::new(0, 3)).await,
        Err(DeltaCdfError::AboveBound { .. })
    ));

    let inventory = table.page(DeltaPageRequest {
        parent_reference: table.root().sections.provider_inventory,
        cursor: None,
        offset: None,
        limit: 100,
    })?;
    let cdf_paths: BTreeSet<_> = inventory
        .items
        .iter()
        .filter_map(|item| match item {
            DeltaPageItem::ProviderInventory(entry)
                if entry.role == DeltaInventoryRole::ChangeDataFeed =>
            {
                Some(entry.path.as_str())
            }
            _ => None,
        })
        .collect();
    assert!(
        cdf_paths
            .iter()
            .any(|path| path.starts_with("_change_data/"))
    );
    assert!(cdf_paths.iter().any(|path| path.contains("996384f7")));
    assert_eq!(table.audit().denied_unadmitted_reads.as_str(), "0");
    Ok(())
}

#[tokio::test]
async fn cdf_capability_is_unsupported_when_historical_input_closure_is_missing() -> TestResult {
    let fixture = copy_fixture(CDF_FIXTURE);
    fs::remove_file(
        fixture
            .path()
            .join("part-00000-996384f7-3fc5-4a5f-9921-6e56269ec2c9-c000.snappy.parquet"),
    )?;
    let table = open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 2)).await?;
    assert_eq!(
        table.root().capabilities.change_data_feed,
        DeltaCapabilityStatus::Unsupported
    );
    assert_eq!(query_scalar(&table, "SELECT COUNT(*) FROM data").await?, 1);
    assert!(
        table
            .cdf_qualification()
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("996384f7"))
    );
    let context = SessionContext::new();
    assert!(matches!(
        table.cdf_plan(&context, DeltaCdfRequest::new(0, 2)).await,
        Err(DeltaCdfError::NotAvailable(_))
    ));
    assert_eq!(table.audit().denied_unadmitted_reads.as_str(), "0");
    Ok(())
}

#[tokio::test]
async fn exact_versions_retain_remove_add_and_query_real_deletion_vector() -> TestResult {
    let fixture = copy_fixture(DV_FIXTURE);
    let version_zero = open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 0)).await?;
    assert_eq!(version_zero.root().bound_version.version.as_str(), "0");
    assert_eq!(
        query_scalar(&version_zero, "SELECT CAST(SUM(value) AS BIGINT) FROM data").await?,
        45
    );
    assert_eq!(version_zero.root().audit.deletion_vectors.as_str(), "0");

    let version_one = open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 1)).await?;
    let root = version_one.root();
    assert_eq!(root.bound_version.version.as_str(), "1");
    assert_eq!(root.audit.active_files.as_str(), "1");
    assert_eq!(root.audit.tombstones.as_str(), "1");
    assert_eq!(root.audit.deletion_vectors.as_str(), "1");
    assert_eq!(
        query_scalar(&version_one, "SELECT CAST(SUM(value) AS BIGINT) FROM data").await?,
        36
    );

    let actions = version_one.page(DeltaPageRequest {
        parent_reference: root.sections.action_occurrences.clone(),
        cursor: None,
        offset: None,
        limit: 100,
    })?;
    assert!(actions.items.iter().any(|item| matches!(
        item,
        DeltaPageItem::ActionOccurrence(action) if action.kind == DeltaActionKind::Remove
    )));
    assert!(actions.items.iter().any(|item| matches!(
        item,
        DeltaPageItem::ActionOccurrence(action)
            if action.kind == DeltaActionKind::Add && action.logical_file_reference.is_some()
    )));

    let inventory = version_one.page(DeltaPageRequest {
        parent_reference: root.sections.provider_inventory,
        cursor: None,
        offset: None,
        limit: 100,
    })?;
    let roles: BTreeSet<_> = inventory
        .items
        .iter()
        .filter_map(|item| match item {
            DeltaPageItem::ProviderInventory(entry) => Some(entry.role),
            _ => None,
        })
        .collect();
    assert_eq!(
        roles,
        BTreeSet::from([
            DeltaInventoryRole::Log,
            DeltaInventoryRole::Data,
            DeltaInventoryRole::DeletionVector,
        ])
    );
    let audit = version_one.audit();
    assert_eq!(audit.denied_mutations.as_str(), "0");
    assert_eq!(audit.denied_unadmitted_reads.as_str(), "0");
    Ok(())
}

#[tokio::test]
async fn current_selection_second_open_rejects_log_drift() -> TestResult {
    let fixture = copy_fixture(DV_FIXTURE);
    let selection = select_current_local(DeltaCurrentLocalOpen::new(fixture.path())).await?;
    assert_eq!(selection.version().as_str(), "1");
    let table = open_selected_local(selection).await?;
    assert_eq!(table.root().bound_version.version.as_str(), "1");

    let selection = select_current_local(DeltaCurrentLocalOpen::new(fixture.path())).await?;
    fs::write(
        fixture.path().join("_delta_log/00000000000000000002.json"),
        b"{\"commitInfo\":{\"timestamp\":1}}\n",
    )?;
    assert!(matches!(
        open_selected_local(selection).await,
        Err(DeltaOpenError::SelectionDrift { .. })
    ));
    Ok(())
}

#[tokio::test]
async fn frozen_provider_inventory_rejects_data_object_drift() -> TestResult {
    let fixture = copy_fixture(DV_FIXTURE);
    let table = open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 1)).await?;
    let data_path = fixture
        .path()
        .join("part-00000-fae5310a-a37d-4e51-827b-c3d5516560ca-c000.snappy.parquet");
    let mut changed = fs::read(&data_path)?;
    changed.push(0);
    fs::write(&data_path, changed)?;

    let provider = table.provider().await?;
    let context = SessionContext::new();
    context.register_table("data", provider)?;
    let error = context
        .sql("SELECT CAST(SUM(value) AS BIGINT) FROM data")
        .await?
        .collect()
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("changed after the Delta provider inventory was frozen"),
        "unexpected error: {error}"
    );
    assert_eq!(table.audit().denied_revision_drifts.as_str(), "1");
    Ok(())
}

#[tokio::test]
async fn name_mapping_and_partition_stats_predicates_keep_delta_semantics() -> TestResult {
    let fixture = copy_fixture(MAPPING_FIXTURE);
    let table = open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 0)).await?;
    let root = table.root();
    assert_eq!(
        root.capabilities.column_mapping,
        DeltaCapabilityStatus::Available
    );
    assert_eq!(root.metadata.partition_columns, vec!["Company Very Short"]);
    assert_eq!(
        query_scalar(
            &table,
            r#"SELECT CAST(SUM(LENGTH("Super Name")) AS BIGINT)
               FROM data WHERE "Company Very Short" = 'BME'"#,
        )
        .await?,
        12
    );
    assert_eq!(
        query_scalar(
            &table,
            r#"SELECT CAST(SUM(LENGTH("Super Name")) AS BIGINT)
               FROM data WHERE "Super Name" = 'Timothy Lamb'"#,
        )
        .await?,
        12
    );
    let paths = table.store.audit().read_paths;
    assert!(paths.keys().any(|path| path.starts_with("8v/")));
    assert!(!paths.keys().any(|path| path.starts_with("BH/")));
    assert_eq!(table.audit().denied_unadmitted_reads.as_str(), "0");

    let cdf_fixture = copy_fixture(MAPPING_FIXTURE);
    mutate_json_actions(
        &cdf_fixture
            .path()
            .join("_delta_log/00000000000000000000.json"),
        |action| {
            if let Some(configuration) = action
                .pointer_mut("/metaData/configuration")
                .and_then(Value::as_object_mut)
            {
                configuration.insert("delta.enableChangeDataFeed".to_owned(), json!("true"));
            }
        },
    );
    fs::remove_file(
        cdf_fixture
            .path()
            .join("_delta_log/00000000000000000000.crc"),
    )?;
    let cdf_table = open_exact_local(DeltaExactLocalOpen::new(cdf_fixture.path(), 0)).await?;
    let qualification = cdf_table.cdf_qualification();
    assert_eq!(
        cdf_table.root().capabilities.change_data_feed,
        DeltaCapabilityStatus::Unsupported,
        "qualification={qualification:?}, configuration={:?}",
        cdf_table.root().metadata.configuration,
    );
    assert!(
        qualification
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("column-mapped"))
    );
    let context = SessionContext::new();
    assert!(matches!(
        cdf_table
            .cdf_plan(&context, DeltaCdfRequest::new(0, 0))
            .await,
        Err(DeltaCdfError::NotAvailable(_))
    ));
    Ok(())
}

#[tokio::test]
async fn checkpoint_reconstruction_retains_raw_artifact_and_typed_occurrence_terminal() -> TestResult
{
    let fixture = copy_fixture(CHECKPOINT_FIXTURE);
    let table = open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 10)).await?;
    let root = table.root();
    assert_eq!(root.bound_version.version.as_str(), "10");
    assert_eq!(
        root.action_coverage.status,
        DeltaActionCoverageStatus::CheckpointOccurrencesUnavailable
    );
    assert!(root.action_coverage.reason.is_some());
    assert_eq!(query_scalar(&table, "SELECT COUNT(*) FROM data").await?, 11);
    let artifacts = table.page(DeltaPageRequest {
        parent_reference: root.sections.log_artifacts,
        cursor: None,
        offset: None,
        limit: 100,
    })?;
    assert!(artifacts.items.iter().any(|item| matches!(
        item,
        DeltaPageItem::LogArtifact(artifact)
            if artifact.kind == DeltaLogArtifactKind::Checkpoint
                && artifact.raw_encoding == "base64"
                && !artifact.retained_raw.is_empty()
    )));
    Ok(())
}

#[tokio::test]
async fn multipart_classic_checkpoint_reconstructs_the_same_bound_snapshot() -> TestResult {
    let fixture = copy_fixture(CHECKPOINT_FIXTURE);
    split_classic_checkpoint_into_two_parts(fixture.path(), 10)?;
    let table = open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 10)).await?;
    assert_eq!(query_scalar(&table, "SELECT COUNT(*) FROM data").await?, 11);
    assert_eq!(
        table.root().action_coverage.checkpoint_artifacts.as_str(),
        "2"
    );
    let artifacts = table.page(DeltaPageRequest {
        parent_reference: table.root().sections.log_artifacts,
        cursor: None,
        offset: None,
        limit: 100,
    })?;
    let checkpoint_paths: BTreeSet<_> = artifacts
        .items
        .iter()
        .filter_map(|item| match item {
            DeltaPageItem::LogArtifact(artifact)
                if artifact.kind == DeltaLogArtifactKind::Checkpoint =>
            {
                Some(artifact.path.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        checkpoint_paths,
        BTreeSet::from([
            "_delta_log/00000000000000000010.checkpoint.0000000001.0000000002.parquet",
            "_delta_log/00000000000000000010.checkpoint.0000000002.0000000002.parquet",
        ])
    );
    Ok(())
}

#[tokio::test]
async fn official_v2_checkpoint_and_sidecar_fail_at_the_pinned_reader_feature_gate() -> TestResult {
    let fixture = copy_fixture(V2_CHECKPOINT_FIXTURE);
    let error = match open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 9)).await {
        Err(error) => error,
        Ok(_) => panic!("the fixed buoyant-kernel compatibility cohort admitted V2Checkpoint"),
    };
    assert!(matches!(
        error,
        DeltaOpenError::UnsupportedReaderFeature(ref reason)
            if reason.contains("V2Checkpoint")
    ));
    assert_eq!(
        crate::open::classify_log_artifact(
            "_delta_log/00000000000000000008.checkpoint.e5ac4dc4-be27-4106-8a55-609707487f83.json"
        ),
        (DeltaLogArtifactKind::Checkpoint, Some(8))
    );
    assert_eq!(
        crate::open::classify_log_artifact(
            "_delta_log/_sidecars/00000000000000000008.checkpoint.0000000001.0000000001.d55fb2cb-b8d3-4362-8572-c52142a9da1f.parquet"
        ),
        (DeltaLogArtifactKind::Checkpoint, Some(8))
    );
    Ok(())
}

#[tokio::test]
async fn official_log_compaction_with_removed_commits_never_claims_complete_occurrences()
-> TestResult {
    let fixture = copy_fixture(CDF_FIXTURE);
    let location =
        Url::from_directory_path(fixture.path()).map_err(|()| "could not construct fixture URL")?;
    let upstream = deltalake::open_table(location).await?;
    deltalake::protocol::log_compaction::compact_logs(&upstream, 0, 2, None).await?;
    let compacted_name = "00000000000000000000.00000000000000000002.compacted.json";
    assert!(
        fixture
            .path()
            .join("_delta_log")
            .join(compacted_name)
            .is_file()
    );

    let table = open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 2)).await?;
    assert_eq!(query_scalar(&table, "SELECT COUNT(*) FROM data").await?, 1);
    assert_eq!(
        table.root().action_coverage.status,
        DeltaActionCoverageStatus::JsonComplete,
        "a redundant compaction must not downgrade complete retained JSON occurrences"
    );
    let artifacts = table.page(DeltaPageRequest {
        parent_reference: table.root().sections.log_artifacts,
        cursor: None,
        offset: None,
        limit: 100,
    })?;
    assert!(artifacts.items.iter().any(|item| matches!(
        item,
        DeltaPageItem::LogArtifact(artifact)
            if artifact.kind == DeltaLogArtifactKind::LogCompaction
                && artifact.path.ends_with(compacted_name)
                && artifact.version.as_ref().map(DeltaDecimal::as_str) == Some("2")
                && artifact.raw_encoding == "utf8"
    )));

    fs::remove_file(fixture.path().join("_delta_log/00000000000000000000.json"))?;
    fs::remove_file(fixture.path().join("_delta_log/00000000000000000001.json"))?;
    let compacted_only = open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 2)).await?;
    assert_eq!(
        compacted_only.root().action_coverage.status,
        DeltaActionCoverageStatus::LogCompactionOccurrencesUnavailable
    );
    assert_eq!(
        serde_json::to_value(compacted_only.root())?["actionCoverage"]["status"],
        "logCompactionOccurrencesUnavailable"
    );
    assert!(
        compacted_only
            .root()
            .action_coverage
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("compaction") && reason.contains("occurrence"))
    );
    assert_eq!(
        query_scalar(&compacted_only, "SELECT COUNT(*) FROM data").await?,
        1
    );
    Ok(())
}

#[tokio::test]
async fn official_writer_schema_evolution_is_exact_across_three_versions() -> TestResult {
    let fixture = tempfile::tempdir()?;
    let location = Url::from_directory_path(fixture.path())
        .map_err(|()| "could not construct schema-evolution URL")?;
    let first = RecordBatch::try_from_iter_with_nullable(vec![(
        "id",
        Arc::new(Int32Array::from(vec![1, 2])) as ArrayRef,
        false,
    )])?;
    let table = deltalake::DeltaTable::try_from_url(location)
        .await?
        .write([first])
        .with_save_mode(SaveMode::ErrorIfExists)
        .await?;
    assert_eq!(table.version(), Some(0));

    let second = RecordBatch::try_from_iter_with_nullable(vec![
        (
            "id",
            Arc::new(Int32Array::from(vec![3, 4])) as ArrayRef,
            false,
        ),
        (
            "tag",
            Arc::new(StringArray::from(vec!["c", "d"])) as ArrayRef,
            true,
        ),
    ])?;
    let table = table
        .write([second])
        .with_save_mode(SaveMode::Append)
        .with_schema_mode(SchemaMode::Merge)
        .await?;
    assert_eq!(table.version(), Some(1));

    let third = RecordBatch::try_from_iter_with_nullable(vec![
        ("id", Arc::new(Int32Array::from(vec![5])) as ArrayRef, false),
        (
            "tag",
            Arc::new(StringArray::from(vec!["e"])) as ArrayRef,
            true,
        ),
        (
            "score",
            Arc::new(Int32Array::from(vec![50])) as ArrayRef,
            true,
        ),
    ])?;
    let table = table
        .write([third])
        .with_save_mode(SaveMode::Append)
        .with_schema_mode(SchemaMode::Merge)
        .await?;
    assert_eq!(table.version(), Some(2));

    let version_zero = open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 0)).await?;
    assert_eq!(
        query_scalar(&version_zero, "SELECT COUNT(*) FROM data").await?,
        2
    );
    assert_eq!(
        query_scalar(&version_zero, "SELECT SUM(id) FROM data").await?,
        3
    );

    let version_one = open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 1)).await?;
    assert_eq!(
        query_scalar(&version_one, "SELECT COUNT(*) FROM data").await?,
        4
    );
    assert_eq!(
        query_scalar(&version_one, "SELECT COUNT(tag) FROM data").await?,
        2
    );

    let version_two = open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 2)).await?;
    assert_eq!(
        query_scalar(&version_two, "SELECT COUNT(*) FROM data").await?,
        5
    );
    assert_eq!(
        query_scalar(&version_two, "SELECT COUNT(tag) FROM data").await?,
        3
    );
    assert_eq!(
        query_scalar(&version_two, "SELECT SUM(score) FROM data").await?,
        50
    );
    assert!(
        version_two
            .root()
            .metadata
            .schema
            .to_string()
            .contains("score")
    );
    Ok(())
}

#[tokio::test]
async fn id_and_nested_column_mapping_use_physical_ids_and_logical_names() -> TestResult {
    let fixture = tempfile::tempdir()?;
    // The physical schema mirrors delta-rs's own nested column-mapping writer
    // contract test at the exact adopted revision; Apache Arrow's Parquet
    // writer emits the official `PARQUET:field_id` annotations.
    write_id_nested_mapping_table(fixture.path())?;
    let table = open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 0)).await?;
    assert_eq!(
        table.root().capabilities.column_mapping,
        DeltaCapabilityStatus::Available
    );
    assert_eq!(query_scalar(&table, "SELECT SUM(id) FROM data").await?, 3);
    assert_eq!(
        query_scalar(
            &table,
            "SELECT CAST(SUM(LENGTH(profile['name'])) AS BIGINT) FROM data",
        )
        .await?,
        6
    );
    assert!(table.root().metadata.schema.to_string().contains("profile"));
    assert_eq!(table.audit().denied_unadmitted_reads.as_str(), "0");
    Ok(())
}

#[tokio::test]
async fn unsupported_catalog_managed_and_external_dv_fail_closed() -> TestResult {
    let unknown = copy_fixture(DV_FIXTURE);
    mutate_json_actions(
        &unknown.path().join("_delta_log/00000000000000000000.json"),
        |action| {
            for pointer in ["/protocol/readerFeatures", "/protocol/writerFeatures"] {
                if let Some(features) = action.pointer_mut(pointer).and_then(Value::as_array_mut) {
                    features.push(json!("prisenaFutureReaderFeature"));
                }
            }
        },
    );
    assert!(matches!(
        open_exact_local(DeltaExactLocalOpen::new(unknown.path(), 0)).await,
        Err(DeltaOpenError::UnsupportedReaderFeature(_))
    ));

    let catalog = copy_fixture(DV_FIXTURE);
    mutate_json_actions(
        &catalog.path().join("_delta_log/00000000000000000000.json"),
        |action| {
            if let Some(features) = action
                .pointer_mut("/protocol/readerFeatures")
                .and_then(Value::as_array_mut)
            {
                features.push(json!("catalogManaged"));
            }
            if let Some(features) = action
                .pointer_mut("/protocol/writerFeatures")
                .and_then(Value::as_array_mut)
            {
                features.push(json!("catalogManaged"));
                features.push(json!("inCommitTimestamp"));
            }
            if let Some(configuration) = action
                .pointer_mut("/metaData/configuration")
                .and_then(Value::as_object_mut)
            {
                configuration.insert("delta.enableInCommitTimestamps".to_owned(), json!("true"));
                configuration.insert(
                    "delta.inCommitTimestampEnablementVersion".to_owned(),
                    json!("0"),
                );
                configuration.insert(
                    "delta.inCommitTimestampEnablementTimestamp".to_owned(),
                    json!("1677811178585"),
                );
            }
        },
    );
    assert!(matches!(
        open_exact_local(DeltaExactLocalOpen::new(catalog.path(), 0)).await,
        Err(DeltaOpenError::CatalogManaged)
    ));

    let external = copy_fixture(DV_FIXTURE);
    mutate_json_actions(
        &external.path().join("_delta_log/00000000000000000001.json"),
        |action| {
            if let Some(vector) = action
                .pointer_mut("/add/deletionVector")
                .and_then(Value::as_object_mut)
            {
                vector.insert("storageType".to_owned(), json!("p"));
                vector.insert(
                    "pathOrInlineDv".to_owned(),
                    json!("https://outside.example/foreign/dv.bin"),
                );
                vector.insert("offset".to_owned(), Value::Null);
            }
        },
    );
    assert!(matches!(
        open_exact_local(DeltaExactLocalOpen::new(external.path(), 1)).await,
        Err(DeltaOpenError::ReferencedPath {
            scope: "deletion vector",
            ..
        })
    ));
    Ok(())
}

#[tokio::test]
async fn unsupported_reader_feature_matrix_stops_before_any_data_read() -> TestResult {
    for feature in [
        "rowTracking",
        "v2Checkpoint",
        "variantShredding-preview",
        "typeWidening",
        "icebergCompatV2",
    ] {
        let fixture = copy_fixture(DV_FIXTURE);
        mutate_json_actions(
            &fixture.path().join("_delta_log/00000000000000000000.json"),
            |action| {
                if let Some(protocol) = action.get_mut("protocol").and_then(Value::as_object_mut) {
                    protocol.insert("minReaderVersion".to_owned(), json!(3));
                    protocol.insert("minWriterVersion".to_owned(), json!(7));
                    let readers = protocol
                        .entry("readerFeatures")
                        .or_insert_with(|| json!([]))
                        .as_array_mut()
                        .unwrap();
                    readers.push(json!(feature));
                    let writers = protocol
                        .entry("writerFeatures")
                        .or_insert_with(|| json!([]))
                        .as_array_mut()
                        .unwrap();
                    writers.push(json!(feature));
                }
            },
        );
        let error = match open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 0)).await {
            Err(error) => error,
            Ok(_) => panic!("unsupported reader feature {feature} was admitted"),
        };
        assert!(
            matches!(error, DeltaOpenError::UnsupportedReaderFeature(_)),
            "{feature} produced {error}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn ambiguous_action_protocol_metadata_and_path_occurrences_fail_closed() -> TestResult {
    let cases = [
        ("protocol", "duplicate protocol action"),
        ("metaData", "duplicate metadata action"),
        ("add", "duplicate or conflicting add action path"),
    ];
    for (key, expected) in cases {
        let fixture = copy_fixture(CDF_FIXTURE);
        let version = if key == "add" { 1 } else { 0 };
        let log = fixture
            .path()
            .join(format!("_delta_log/{version:020}.json"));
        let duplicate = first_action(&log, key);
        append_action(&log, &duplicate);
        let error = match open_exact_local(DeltaExactLocalOpen::new(fixture.path(), version)).await
        {
            Err(error) => error,
            Ok(_) => panic!("ambiguous {key} occurrence was admitted"),
        };
        assert!(matches!(
            error,
            DeltaOpenError::LogDecode(ref reason) if reason.contains(expected)
        ));
    }

    let conflict = copy_fixture(CDF_FIXTURE);
    let log = conflict.path().join("_delta_log/00000000000000000001.json");
    let add = first_action(&log, "add");
    let add_path = add.pointer("/add/path").and_then(Value::as_str).unwrap();
    append_action(
        &log,
        &json!({"cdc": {
            "path": add_path,
            "partitionValues": {},
            "dataChange": false,
            "size": add.pointer("/add/size").cloned().unwrap()
        }}),
    );
    let error = match open_exact_local(DeltaExactLocalOpen::new(conflict.path(), 1)).await {
        Err(error) => error,
        Ok(_) => panic!("conflicting data/CDF path was admitted"),
    };
    assert!(matches!(
        error,
        DeltaOpenError::LogDecode(ref reason) if reason.contains("conflicting data/CDF action path")
    ));

    let multi_key = copy_fixture(CDF_FIXTURE);
    let log = multi_key
        .path()
        .join("_delta_log/00000000000000000000.json");
    mutate_json_actions(&log, |action| {
        if action.get("protocol").is_some() {
            action
                .as_object_mut()
                .unwrap()
                .insert("commitInfo".to_owned(), json!({"timestamp": 1}));
        }
    });
    let error = match open_exact_local(DeltaExactLocalOpen::new(multi_key.path(), 0)).await {
        Err(error) => error,
        Ok(_) => panic!("one occurrence carrying two Delta actions was admitted"),
    };
    assert!(matches!(
        error,
        DeltaOpenError::LogDecode(ref reason) if reason.contains("multiple action keys")
    ));
    Ok(())
}

#[tokio::test]
async fn official_writer_larger_log_remains_bounded_and_fully_pageable() -> TestResult {
    const LAST_VERSION: u64 = 48;
    let fixture = tempfile::tempdir()?;
    let location = Url::from_directory_path(fixture.path())
        .map_err(|()| "could not construct scale fixture URL")?;
    let batch = |value: i32| {
        RecordBatch::try_from_iter_with_nullable(vec![(
            "id",
            Arc::new(Int32Array::from(vec![value])) as ArrayRef,
            false,
        )])
    };
    let mut table = deltalake::DeltaTable::try_from_url(location)
        .await?
        .write([batch(0)?])
        .with_save_mode(SaveMode::ErrorIfExists)
        .await?;
    for version in 1..=LAST_VERSION {
        table = table
            .write([batch(i32::try_from(version)?)?])
            .with_save_mode(SaveMode::Append)
            .await?;
    }
    assert_eq!(table.version(), Some(LAST_VERSION));

    let bound = open_exact_local(DeltaExactLocalOpen::new(fixture.path(), LAST_VERSION)).await?;
    assert_eq!(
        bound.root().audit.active_files.as_str(),
        (LAST_VERSION + 1).to_string()
    );
    assert_eq!(
        query_scalar(&bound, "SELECT SUM(id) FROM data").await?,
        i64::try_from(LAST_VERSION * (LAST_VERSION + 1) / 2)?
    );

    let mut cursor = None;
    let mut observed = 0_usize;
    loop {
        let page = bound.page(DeltaPageRequest {
            parent_reference: bound.root().sections.action_occurrences,
            cursor,
            offset: None,
            limit: 17,
        })?;
        observed += page.items.len();
        cursor = page.next_cursor;
        if cursor.is_none() {
            assert_eq!(observed.to_string(), page.total_items.as_str());
            break;
        }
    }

    let mut limited = DeltaExactLocalOpen::new(fixture.path(), LAST_VERSION);
    limited.limits.log_artifacts = 32;
    assert!(matches!(
        open_exact_local(limited).await,
        Err(DeltaOpenError::BoundExceeded {
            scope: "log artifacts",
            ..
        })
    ));
    Ok(())
}

#[tokio::test]
async fn opaque_pages_bounds_decimal_strings_and_audit_are_exact() -> TestResult {
    assert_eq!(
        DeltaDecimal::from_u64(u64::MAX).as_str(),
        "18446744073709551615"
    );
    assert_eq!(
        DeltaDecimal::from_i64(i64::MIN).as_str(),
        "-9223372036854775808"
    );
    assert_eq!(
        serde_json::to_value(DeltaInventoryRevision::LocalFileStamp {
            modified_nanos: DeltaDecimal::from_u128(u128::MAX),
        })?,
        json!({
            "kind": "localFileStamp",
            "modifiedNanos": u128::MAX.to_string()
        })
    );

    let fixture = copy_fixture(DV_FIXTURE);
    let mut limited = DeltaExactLocalOpen::new(fixture.path(), 1);
    limited.limits.log_bytes = 1;
    assert!(matches!(
        open_exact_local(limited).await,
        Err(DeltaOpenError::BoundExceeded {
            scope: "log bytes",
            ..
        })
    ));

    let table = open_exact_local(DeltaExactLocalOpen::new(fixture.path(), 1)).await?;
    let numeric = table.remeasure_retained_audit()?;
    assert!(numeric.agrees);
    assert_eq!(numeric.measured.active_files, 1);
    assert!(
        numeric.measured.provider_inventory_bytes
            < numeric.measured.provider_inventory_entries * 2_000
    );
    let root_sections = table.root().sections.clone();
    let first = table.page(DeltaPageRequest {
        parent_reference: root_sections.action_occurrences.clone(),
        cursor: None,
        offset: None,
        limit: 1,
    })?;
    assert_eq!(first.items.len(), 1);
    let cursor = first.next_cursor.expect("fixture has multiple actions");
    let second = table.page(DeltaPageRequest {
        parent_reference: root_sections.action_occurrences.clone(),
        cursor: Some(cursor.clone()),
        offset: None,
        limit: 1,
    })?;
    assert_eq!(second.items.len(), 1);

    // An offset addresses the same window the arena's own cursor does, which is
    // what lets a reader step backwards. A cursor still wins when both arrive:
    // it is the more specific address.
    let by_offset = table.page(DeltaPageRequest {
        parent_reference: root_sections.action_occurrences.clone(),
        cursor: None,
        offset: Some(1),
        limit: 1,
    })?;
    assert_eq!(by_offset.items, second.items);
    assert_eq!(by_offset.offset.as_str(), "1");
    let cursor_wins = table.page(DeltaPageRequest {
        parent_reference: root_sections.action_occurrences.clone(),
        cursor: Some(cursor.clone()),
        offset: Some(0),
        limit: 1,
    })?;
    assert_eq!(cursor_wins.items, second.items);
    // An offset past the end reports where the window actually landed rather
    // than where it was asked to start.
    let past_end = table.page(DeltaPageRequest {
        parent_reference: root_sections.action_occurrences.clone(),
        cursor: None,
        offset: Some(9_999),
        limit: 1,
    })?;
    assert!(past_end.items.is_empty());
    assert_eq!(past_end.offset.as_str(), past_end.total_items.as_str());

    assert!(matches!(
        table.page(DeltaPageRequest {
            parent_reference: "forged-parent".to_owned(),
            cursor: None,
            offset: None,
            limit: 1,
        }),
        Err(DeltaReferenceError::UnknownParent)
    ));
    assert!(matches!(
        table.page(DeltaPageRequest {
            parent_reference: table.root().sections.action_occurrences,
            cursor: Some(format!("{cursor}x")),
            offset: None,
            limit: 1,
        }),
        Err(DeltaReferenceError::ForgedCursor)
    ));
    let serialized = serde_json::to_value(table.root())?;
    assert!(serialized["audit"]["retainedBytes"].is_string());
    assert!(serialized["boundVersion"]["version"].is_string());
    assert_eq!(table.audit().denied_mutations.as_str(), "0");

    let mut changed = table;
    changed.retained_bytes += 1;
    assert!(!changed.remeasure_retained_audit()?.agrees);
    assert!(matches!(
        checked_opaque_handles(DeltaNumericResourceVector {
            log_artifacts: u64::MAX,
            action_occurrences: 1,
            ..DeltaNumericResourceVector::default()
        }),
        Err(DeltaOpenError::RetainedMeasurementOverflow)
    ));
    Ok(())
}
