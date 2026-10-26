//! Trusted official-fixture compatibility tests, without native source authority.
use std::sync::Arc;

use arrow_array::{BooleanArray, Int32Array, RecordBatch, StringArray};
use datafusion::prelude::SessionContext;
use hudi_core::config::HudiConfigs;
use hudi_core::config::table::{BaseFileFormatValue, HudiTableConfig};
use hudi_core::file_group::base_file::reader::create_base_file_reader;
use hudi_core::storage::Storage;
use hudi_datafusion::HudiDataSource;
use hudi_test::SampleTable;

async fn query(path: &str, sql: &str) -> Vec<RecordBatch> {
    query_with_options(path, sql, &[]).await
}

async fn query_with_options(path: &str, sql: &str, options: &[(&str, &str)]) -> Vec<RecordBatch> {
    let context = SessionContext::new();
    let provider = HudiDataSource::new_with_options(path, options.iter().copied())
        .await
        .expect("official fixture opens");
    context
        .register_table("fixture", Arc::new(provider))
        .expect("register provider");
    let first = context
        .sql(sql)
        .await
        .expect("plan")
        .collect()
        .await
        .expect("execute");
    let second = context
        .sql(sql)
        .await
        .expect("replan")
        .collect()
        .await
        .expect("fresh scan");
    assert_eq!(
        first, second,
        "a second scan must preserve the fixture result"
    );
    first
}

fn id_name_active(batches: &[RecordBatch]) -> Vec<(i32, String, bool)> {
    batches
        .iter()
        .flat_map(|batch| {
            let ids = batch
                .column(0)
                .as_any()
                .downcast_ref::<Int32Array>()
                .expect("id type");
            let names = batch
                .column(1)
                .as_any()
                .downcast_ref::<StringArray>()
                .expect("name type");
            let active = batch
                .column(2)
                .as_any()
                .downcast_ref::<BooleanArray>()
                .expect("active type");
            (0..batch.num_rows())
                .map(|i| (ids.value(i), names.value(i).to_owned(), active.value(i)))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[tokio::test]
async fn cow_v6_updates_filter_projection_and_repeat_scan() {
    // Spark-authored SQL beside this official fixture updates Alice to false,
    // inserts Diana, and retains Bob/Carol. Filter-only byteField is not output.
    let batches = query(
        &SampleTable::V6Nonpartitioned.path_to_cow_fresh(),
        "SELECT id, name, \"isActive\" FROM fixture WHERE \"byteField\" = 1 ORDER BY id",
    )
    .await;
    assert_eq!(
        id_name_active(&batches),
        vec![
            (1, "Alice".to_owned(), false),
            (3, "Carol".to_owned(), true),
            (4, "Diana".to_owned(), true),
        ]
    );
}

#[tokio::test]
async fn cow_v9_replacecommit_excludes_old_file_groups() {
    // The fixture's final INSERT OVERWRITE TABLE replaces TXN-001..008.
    let batches = query(
        &SampleTable::V9TxnsSimpleOverwrite.path_to_cow_fresh(),
        "SELECT txn_id FROM fixture ORDER BY txn_id",
    )
    .await;
    let ids: Vec<_> = batches
        .iter()
        .flat_map(|batch| {
            let values = batch
                .column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .expect("txn_id type");
            values
                .iter()
                .map(|value| value.expect("non-null id").to_owned())
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(ids, ["TXN-101", "TXN-102", "TXN-103"]);
}

#[tokio::test]
async fn mor_v6_parquet_rollback_has_independent_expected_rows() {
    let batches = query(
        &SampleTable::V6NonpartitionedRollback.path_to_mor_parquet_fresh(),
        "SELECT id, name, \"isActive\" FROM fixture ORDER BY id",
    )
    .await;
    assert_eq!(
        id_name_active(&batches),
        vec![
            (1, "Alice".to_owned(), true),
            (2, "Bob".to_owned(), true),
            (3, "Carol".to_owned(), true),
        ]
    );
}

#[test]
fn lance_without_feature_refuses_before_opening_a_file() {
    let configs = Arc::new(HudiConfigs::new([(
        HudiTableConfig::BasePath,
        "file:///definitely-not-a-hudi-probe-source",
    )]));
    let storage = Storage::new(Arc::new(std::collections::HashMap::new()), configs)
        .expect("local adapter construction does not open source");
    let error = create_base_file_reader(&storage, &BaseFileFormatValue::Lance)
        .err()
        .expect("unselected Lance must refuse");
    assert!(
        matches!(error, hudi_core::storage::error::StorageError::UnsupportedBaseFileFormat(message)
        if message.contains("lance feature"))
    );
}

#[tokio::test]
async fn mor_v6_update_differs_from_read_optimized_base() {
    // Official Spark SQL writes Alice=true, then appends Alice=false in a
    // Parquet log block. A base-only implementation must fail this oracle.
    let path = SampleTable::V6SimplekeygenNonhivestyle.path_to_mor_parquet_fresh();
    let sql = "SELECT id, name, \"isActive\" FROM fixture WHERE \"byteField\" = 10 ORDER BY id";
    let snapshot = id_name_active(&query(&path, sql).await);
    let base_only = id_name_active(
        &query_with_options(
            &path,
            sql,
            &[("hoodie.read.use.read_optimized.mode", "true")],
        )
        .await,
    );
    assert_eq!(
        snapshot,
        vec![
            (1, "Alice".to_owned(), false),
            (3, "Carol".to_owned(), true)
        ]
    );
    assert_eq!(
        base_only,
        vec![(1, "Alice".to_owned(), true), (3, "Carol".to_owned(), true)]
    );
    assert_ne!(snapshot, base_only);
}
