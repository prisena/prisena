use std::collections::BTreeSet;
use std::error::Error;
use std::sync::Arc;

use datafusion::arrow::array::Int64Array;
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::prelude::SessionContext;
use object_store::memory::InMemory;
use object_store::path::Path;
use object_store::{ObjectStore, ObjectStoreExt};
use prisena_delta_plugin_route_spike::{ReadOnlyAuditStore, fixtures::verified_official_fixtures};
use serde_json::{Value, json};
use url::Url;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

const DV_FIXTURE: &str = "table-with-dv-small";
const COLUMN_MAPPING_FIXTURE: &str = "table_with_column_mapping";
const DV_VERSION_ONE_LOG: &str = "_delta_log/00000000000000000001.json";

#[derive(Clone, Copy, Debug, Default)]
enum FixtureMutation {
    #[default]
    None,
    UnknownReaderFeature,
    CatalogManaged,
    ExternalDeletionVector,
}

struct OpenedFixture {
    table: deltalake::DeltaTable,
    audit: Arc<ReadOnlyAuditStore>,
}

struct QueryEvidence {
    batches: Vec<RecordBatch>,
    audit: Arc<ReadOnlyAuditStore>,
}

fn mutate_log(relative: &str, bytes: Vec<u8>, mutation: FixtureMutation) -> Vec<u8> {
    let applies = match mutation {
        FixtureMutation::None => false,
        FixtureMutation::UnknownReaderFeature | FixtureMutation::CatalogManaged => {
            relative == "_delta_log/00000000000000000000.json"
        }
        FixtureMutation::ExternalDeletionVector => relative == DV_VERSION_ONE_LOG,
    };
    if !applies {
        return bytes;
    }

    let text = String::from_utf8(bytes).unwrap();
    let mut output = String::new();
    for line in text.lines() {
        let mut action: Value = serde_json::from_str(line).unwrap();
        match mutation {
            FixtureMutation::None => unreachable!(),
            FixtureMutation::UnknownReaderFeature => {
                if let Some(features) = action
                    .pointer_mut("/protocol/readerFeatures")
                    .and_then(Value::as_array_mut)
                {
                    features.push(json!("prisenaFutureReaderFeature"));
                }
                if let Some(features) = action
                    .pointer_mut("/protocol/writerFeatures")
                    .and_then(Value::as_array_mut)
                {
                    features.push(json!("prisenaFutureReaderFeature"));
                }
            }
            FixtureMutation::CatalogManaged => {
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
                    configuration
                        .insert("delta.enableInCommitTimestamps".to_owned(), json!("true"));
                    configuration.insert(
                        "delta.inCommitTimestampEnablementVersion".to_owned(),
                        json!("0"),
                    );
                    configuration.insert(
                        "delta.inCommitTimestampEnablementTimestamp".to_owned(),
                        json!("1677811178585"),
                    );
                }
                if let Some(commit_info) =
                    action.get_mut("commitInfo").and_then(Value::as_object_mut)
                {
                    commit_info.insert("inCommitTimestamp".to_owned(), json!(1677811178585_i64));
                }
            }
            FixtureMutation::ExternalDeletionVector => {
                if let Some(vector) = action
                    .pointer_mut("/add/deletionVector")
                    .and_then(Value::as_object_mut)
                {
                    vector.insert("storageType".to_owned(), json!("p"));
                    vector.insert(
                        "pathOrInlineDv".to_owned(),
                        json!("https://outside.example/foreign/deletion-vector.bin"),
                    );
                    vector.insert("offset".to_owned(), Value::Null);
                }
            }
        }
        output.push_str(&serde_json::to_string(&action).unwrap());
        output.push('\n');
    }
    output.into_bytes()
}

async fn stage_fixture(
    fixture: &str,
    mutation: FixtureMutation,
) -> TestResult<(Arc<ReadOnlyAuditStore>, Arc<dyn ObjectStore>)> {
    let seed = Arc::new(InMemory::new());
    let prefix = format!("{fixture}/");
    for (path, bytes) in verified_official_fixtures()? {
        let Some(relative) = path.strip_prefix(&prefix) else {
            continue;
        };
        let bytes = mutate_log(relative, bytes, mutation);
        seed.put(&Path::from(relative), bytes.into()).await?;
    }

    let audit = Arc::new(ReadOnlyAuditStore::new(seed as Arc<dyn ObjectStore>));
    let object_store: Arc<dyn ObjectStore> = audit.clone();
    Ok((audit, object_store))
}

async fn open_fixture(
    fixture: &str,
    version: u64,
    mutation: FixtureMutation,
) -> TestResult<OpenedFixture> {
    let (audit, object_store) = stage_fixture(fixture, mutation).await?;
    let location = Url::parse("memory:///")?;
    let table = deltalake::DeltaTableBuilder::from_url(location.clone())?
        .with_storage_backend(object_store, location)
        .with_version(version)
        .load()
        .await?;

    Ok(OpenedFixture { table, audit })
}

async fn query_sql(
    fixture: &str,
    version: u64,
    mutation: FixtureMutation,
    sql: &str,
) -> TestResult<QueryEvidence> {
    let opened = open_fixture(fixture, version, mutation).await?;
    let provider = opened.table.table_provider().await?;
    assert!(
        provider
            .downcast_ref::<deltalake::delta_datafusion::DeltaScanNext>()
            .is_some(),
        "all correctness queries must use DeltaScanNext"
    );

    let context = SessionContext::new();
    context.register_table("data", provider)?;
    let batches = context.sql(sql).await?.collect().await?;

    Ok(QueryEvidence {
        batches,
        audit: opened.audit,
    })
}

async fn query_count(
    fixture: &str,
    version: u64,
    mutation: FixtureMutation,
    predicate: Option<&str>,
) -> TestResult<QueryEvidence> {
    let sql = predicate.map_or_else(
        || "SELECT COUNT(*) AS metric FROM data".to_owned(),
        |predicate| format!("SELECT COUNT(*) AS metric FROM data WHERE {predicate}"),
    );
    query_sql(fixture, version, mutation, &sql).await
}

fn row_count(batches: &[RecordBatch]) -> i64 {
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].num_rows(), 1);
    batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap()
        .value(0)
}

fn data_paths(audit: &ReadOnlyAuditStore) -> BTreeSet<String> {
    audit
        .read_paths()
        .into_iter()
        .filter(|path| path.ends_with(".parquet") && !path.contains("_delta_log/"))
        .collect()
}

#[tokio::test]
async fn exact_versions_replay_remove_add_and_apply_real_deletion_vector() -> TestResult {
    let version_zero = query_sql(
        DV_FIXTURE,
        0,
        FixtureMutation::None,
        "SELECT CAST(SUM(value) AS BIGINT) AS metric FROM data",
    )
    .await?;
    assert_eq!(row_count(&version_zero.batches), 45);
    assert!(
        version_zero
            .audit
            .read_paths()
            .iter()
            .all(|path| !path.ends_with(".bin"))
    );
    assert_eq!(version_zero.audit.denied_mutations(), 0);

    let opened = open_fixture(DV_FIXTURE, 1, FixtureMutation::None).await?;
    let provider = opened.table.table_provider().await?;
    let delta_provider = provider
        .downcast_ref::<deltalake::delta_datafusion::DeltaScanNext>()
        .expect("expected DeltaScanNext");
    let context = SessionContext::new();
    let vectors = delta_provider.deletion_vectors(&context.state()).await?;
    assert_eq!(vectors.len(), 1);
    assert_eq!(
        vectors[0].keep_mask,
        vec![false, true, true, true, true, true, true, true, true, false]
    );
    context.register_table("data", provider)?;
    let batches = context
        .sql("SELECT CAST(SUM(value) AS BIGINT) AS metric FROM data")
        .await?
        .collect()
        .await?;
    assert_eq!(row_count(&batches), 36);
    assert!(
        opened
            .audit
            .read_paths()
            .iter()
            .any(|path| path.ends_with(".bin")),
        "the real external deletion-vector bytes must be read"
    );
    assert_eq!(opened.audit.denied_mutations(), 0);

    // An exact pre-deletion num_rows statistic must never optimize COUNT(*)
    // into the physical row count. This is a distinct regression from SUM.
    let count = query_count(DV_FIXTURE, 1, FixtureMutation::None, None).await?;
    assert_eq!(row_count(&count.batches), 8);

    Ok(())
}

#[tokio::test]
async fn classic_checkpoint_queries_reconstruct_eleven_rows() -> TestResult {
    // The official fixture's column is a payload named `version`, not the
    // transaction Log Version. Establish its expected values independently
    // from the physical files; this fixture has no Remove actions or DVs.
    let mut physical = Vec::new();
    for (path, bytes) in verified_official_fixtures()? {
        let Some(relative) = path.strip_prefix("simple_table_with_checkpoint/") else {
            continue;
        };
        if relative.ends_with(".parquet") && !relative.starts_with("_delta_log/") {
            let reader = parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(
                bytes::Bytes::from(bytes),
            )?
            .build()?;
            for batch in reader {
                let batch = batch?;
                let array = batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<datafusion::arrow::array::Int32Array>()
                    .unwrap();
                physical.extend_from_slice(array.values());
            }
        }
    }
    physical.sort();
    assert_eq!(physical, [0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    let evidence = query_sql(
        "simple_table_with_checkpoint",
        10,
        FixtureMutation::None,
        "SELECT CAST(SUM(version) AS BIGINT), COUNT(*) FROM data",
    )
    .await?;
    assert_eq!(row_count(&evidence.batches), 45);
    assert_eq!(
        evidence.batches[0]
            .column(1)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        11
    );
    assert!(
        evidence
            .audit
            .read_paths()
            .iter()
            .any(|path| path.ends_with(".checkpoint.parquet"))
    );
    assert_eq!(evidence.audit.denied_mutations(), 0);
    let rows = query_sql(
        "simple_table_with_checkpoint",
        10,
        FixtureMutation::None,
        "SELECT version FROM data ORDER BY version",
    )
    .await?;
    let logical: Vec<i32> = rows
        .batches
        .iter()
        .flat_map(|batch| {
            batch
                .column(0)
                .as_any()
                .downcast_ref::<datafusion::arrow::array::Int32Array>()
                .unwrap()
                .values()
                .to_vec()
        })
        .collect();
    assert_eq!(logical, physical);
    Ok(())
}

#[tokio::test]
async fn v2_json_checkpoint_sidecars_execute_all_logical_rows() -> TestResult {
    let evidence = query_sql(
        "checkpoint-v2-table",
        9,
        FixtureMutation::None,
        "SELECT CAST(SUM(id) AS BIGINT) FROM data",
    )
    .await?;
    assert_eq!(row_count(&evidence.batches), 990);
    assert!(
        evidence
            .audit
            .read_paths()
            .iter()
            .any(|path| path.contains(".checkpoint.") && path.ends_with(".json"))
    );
    assert!(
        evidence
            .audit
            .read_paths()
            .iter()
            .any(|path| path.contains("_sidecars/") && path.ends_with(".parquet"))
    );
    assert_eq!(evidence.audit.denied_mutations(), 0);
    Ok(())
}

#[tokio::test]
async fn name_mapping_partition_and_stats_predicates_use_physical_evidence() -> TestResult {
    let all = query_count(COLUMN_MAPPING_FIXTURE, 0, FixtureMutation::None, None).await?;
    assert_eq!(row_count(&all.batches), 5);

    let partition = query_sql(
        COLUMN_MAPPING_FIXTURE,
        0,
        FixtureMutation::None,
        r#"SELECT CAST(SUM(LENGTH("Super Name")) AS BIGINT) AS metric
           FROM data WHERE "Company Very Short" = 'BME'"#,
    )
    .await?;
    assert_eq!(row_count(&partition.batches), 12);
    assert_eq!(
        data_paths(&partition.audit),
        BTreeSet::from([
            "8v/part-00001-69b4a452-aeac-4ffa-bf5c-a0c2833d05eb.c000.zstd.parquet".to_owned()
        ])
    );

    let stats = query_sql(
        COLUMN_MAPPING_FIXTURE,
        0,
        FixtureMutation::None,
        r#"SELECT CAST(SUM(LENGTH("Super Name")) AS BIGINT) AS metric
           FROM data WHERE "Super Name" = 'Timothy Lamb'"#,
    )
    .await?;
    assert_eq!(row_count(&stats.batches), 12);
    assert_eq!(
        data_paths(&stats.audit),
        BTreeSet::from([
            "8v/part-00001-69b4a452-aeac-4ffa-bf5c-a0c2833d05eb.c000.zstd.parquet".to_owned()
        ])
    );

    let pruned = query_count(
        COLUMN_MAPPING_FIXTURE,
        0,
        FixtureMutation::None,
        Some(r#""Super Name" = 'ZZZ Not Present'"#),
    )
    .await?;
    assert_eq!(row_count(&pruned.batches), 0);
    assert!(data_paths(&pruned.audit).is_empty());
    assert_eq!(partition.audit.denied_mutations(), 0);
    assert_eq!(stats.audit.denied_mutations(), 0);
    assert_eq!(pruned.audit.denied_mutations(), 0);

    Ok(())
}

#[tokio::test]
async fn unsupported_reader_feature_fails_before_query() -> TestResult {
    let (audit, object_store) =
        stage_fixture(DV_FIXTURE, FixtureMutation::UnknownReaderFeature).await?;
    let location = Url::parse("memory:///")?;
    let opened = deltalake::DeltaTableBuilder::from_url(location.clone())?
        .with_storage_backend(object_store, location)
        .with_version(0)
        .load()
        .await;
    let error = opened.unwrap_err().to_string();
    assert!(
        error.contains("prisenaFutureReaderFeature") || error.contains("Unsupported"),
        "unexpected error: {error}"
    );
    assert!(data_paths(&audit).is_empty());
    assert_eq!(audit.denied_mutations(), 0);
    Ok(())
}

#[tokio::test]
async fn out_of_authority_deletion_vector_fails_before_foreign_read() -> TestResult {
    let opened = open_fixture(DV_FIXTURE, 1, FixtureMutation::ExternalDeletionVector).await?;
    let provider = opened.table.table_provider().await?;
    let context = SessionContext::new();
    context.register_table("data", provider)?;
    let result = match context.sql("SELECT COUNT(*) FROM data").await {
        Ok(frame) => frame.collect().await,
        Err(error) => Err(error),
    };
    let error = result.unwrap_err().to_string();
    assert!(
        error.contains("outside table root") || error.contains("outside.example"),
        "unexpected error: {error}"
    );
    assert!(
        opened
            .audit
            .read_paths()
            .iter()
            .all(|path| !path.contains("foreign/deletion-vector.bin"))
    );
    assert_eq!(opened.audit.denied_mutations(), 0);
    Ok(())
}

#[tokio::test]
async fn catalog_managed_path_open_must_fail_closed() -> TestResult {
    let (audit, object_store) = stage_fixture(DV_FIXTURE, FixtureMutation::CatalogManaged).await?;
    let location = Url::parse("memory:///")?;
    let opened = deltalake::DeltaTableBuilder::from_url(location.clone())?
        .with_storage_backend(object_store, location)
        .with_version(0)
        .load()
        .await;
    assert!(
        opened.is_err(),
        "dependency-admission blocker: published provider accepted catalogManaged from a path-only open"
    );
    let error = opened.unwrap_err().to_string();
    assert!(
        error.contains("max_catalog_version")
            || error.contains("catalog-managed")
            || error.contains("catalogManaged"),
        "unexpected error: {error}"
    );
    assert!(data_paths(&audit).is_empty());
    assert_eq!(audit.denied_mutations(), 0);
    Ok(())
}
