use std::error::Error;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;

use datafusion::arrow::array::Int64Array;
use datafusion::prelude::SessionContext;
use object_store::memory::InMemory;
use object_store::path::Path;
use object_store::{ObjectStoreExt, PutPayload};
use serde_json::{Value, json};
use url::Url;

use super::*;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

fn fixture_source(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/delta")
        .join(name)
}

async fn upload_directory(store: &InMemory, root: &Path, source: &FsPath) -> TestResult {
    let mut pending = vec![source.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                pending.push(entry.path());
                continue;
            }
            let relative = entry.path().strip_prefix(source)?.to_path_buf();
            let location = Path::from_iter(
                root.parts().chain(
                    relative
                        .iter()
                        .map(|part| part.to_string_lossy().into_owned().into()),
                ),
            );
            store
                .put(&location, PutPayload::from(std::fs::read(entry.path())?))
                .await?;
        }
    }
    Ok(())
}

fn scalar_i64(batches: &[datafusion::arrow::record_batch::RecordBatch]) -> i64 {
    batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .expect("scalar i64")
        .value(0)
}

fn full_path(root: &Path, relative: &str) -> Path {
    let relative = Path::parse(relative).unwrap();
    Path::from_iter(root.parts().chain(relative.parts()))
}

async fn query_scalar(table: &DeltaBoundObjectStoreTable, sql: &str) -> TestResult<i64> {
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

async fn mutate_json_actions(
    store: &InMemory,
    path: &Path,
    mutator: impl Fn(&mut Value),
) -> TestResult {
    let input = store.get(path).await?.bytes().await?;
    let mut output = String::new();
    for line in std::str::from_utf8(&input)?.lines() {
        let mut action: Value = serde_json::from_str(line)?;
        mutator(&mut action);
        output.push_str(&serde_json::to_string(&action)?);
        output.push('\n');
    }
    store.put(path, PutPayload::from(output)).await?;
    Ok(())
}

fn inventory_path(table: &DeltaBoundObjectStoreTable, role: DeltaInventoryRole) -> String {
    let root = table.root();
    let page = table
        .page(DeltaPageRequest {
            parent_reference: root.sections.provider_inventory,
            cursor: None,
            offset: None,
            limit: 500,
        })
        .unwrap();
    page.items
        .into_iter()
        .find_map(|item| match item {
            DeltaPageItem::ProviderInventory(entry) if entry.role == role => Some(entry.path),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {role:?} inventory path"))
}

async fn open_dv_fixture(
    label: &str,
) -> TestResult<(Arc<InMemory>, Path, DeltaBoundObjectStoreTable)> {
    let store = Arc::new(InMemory::new());
    let prefix = Path::parse(format!("drift/{label}"))?;
    upload_directory(&store, &prefix, &fixture_source("table-with-dv-small")).await?;
    let table = open_exact_object_store(DeltaExactObjectStoreOpen::new(
        store.clone(),
        Url::parse(&format!("memory:///drift/{label}"))?,
        prefix.clone(),
        1,
    ))
    .await?;
    Ok((store, prefix, table))
}

#[tokio::test]
async fn caller_owned_store_exact_version_preserves_deletion_vector_query_semantics() -> TestResult
{
    let store = Arc::new(InMemory::new());
    let prefix = Path::parse("authorized/table")?;
    upload_directory(&store, &prefix, &fixture_source("table-with-dv-small")).await?;

    let version_zero = open_exact_object_store(DeltaExactObjectStoreOpen::new(
        store.clone(),
        Url::parse("memory:///authorized/table")?,
        prefix.clone(),
        0,
    ))
    .await?;
    assert_eq!(
        query_scalar(&version_zero, "SELECT CAST(SUM(value) AS BIGINT) FROM data",).await?,
        45
    );
    version_zero.validate_provider_inventory().await?;

    let table = open_exact_object_store(DeltaExactObjectStoreOpen::new(
        store,
        Url::parse("memory:///authorized/table")?,
        prefix,
        1,
    ))
    .await?;

    assert_eq!(table.root().bound_version.version.as_str(), "1");
    assert_eq!(
        query_scalar(&table, "SELECT CAST(SUM(value) AS BIGINT) FROM data").await?,
        36
    );
    table.validate_provider_inventory().await?;
    assert!(table.remeasure_retained_audit()?.agrees);
    assert_eq!(table.audit().denied_mutations.as_str(), "0");
    assert_eq!(table.audit().denied_unadmitted_reads.as_str(), "0");
    Ok(())
}

#[tokio::test]
async fn caller_owned_store_name_mapping_and_pruning_match_delta_semantics() -> TestResult {
    let store = Arc::new(InMemory::new());
    let prefix = Path::parse("tenant/mapped")?;
    upload_directory(
        &store,
        &prefix,
        &fixture_source("table_with_column_mapping"),
    )
    .await?;
    let table = open_exact_object_store(DeltaExactObjectStoreOpen::new(
        store,
        Url::parse("memory:///tenant/mapped")?,
        prefix,
        0,
    ))
    .await?;

    let before_query = table.store.audit();
    assert!(before_query.read_bytes_by_path.iter().all(|(path, bytes)| {
        !path.ends_with(".parquet") || path.contains("_delta_log/") || *bytes == 0
    }));
    assert_eq!(
        query_scalar(
            &table,
            r#"SELECT CAST(SUM(LENGTH("Super Name")) AS BIGINT)
               FROM data WHERE "Company Very Short" = 'BME'"#,
        )
        .await?,
        12
    );
    let after_query = table.store.audit();
    assert!(
        after_query
            .read_bytes_by_path
            .iter()
            .any(|(path, bytes)| path.contains("/8v/") && *bytes > 0)
    );
    assert!(
        !after_query
            .read_bytes_by_path
            .iter()
            .any(|(path, bytes)| path.contains("/BH/") && *bytes > 0)
    );
    table.validate_provider_inventory().await?;
    Ok(())
}

#[tokio::test]
async fn remote_checkpoint_and_nested_log_evidence_are_bounded_and_revisioned() -> TestResult {
    let store = Arc::new(InMemory::new());
    let prefix = Path::parse("tenant/checkpoint")?;
    upload_directory(
        &store,
        &prefix,
        &fixture_source("simple_table_with_checkpoint"),
    )
    .await?;
    store
        .put(
            &full_path(&prefix, "_delta_log/_sidecars/retained-evidence.bin"),
            PutPayload::from("bounded-sidecar-evidence"),
        )
        .await?;
    let table = open_exact_object_store(DeltaExactObjectStoreOpen::new(
        store,
        Url::parse("memory:///tenant/checkpoint")?,
        prefix,
        10,
    ))
    .await?;
    assert_eq!(query_scalar(&table, "SELECT COUNT(*) FROM data").await?, 11);
    let root = table.root();
    let artifacts = table.page(DeltaPageRequest {
        parent_reference: root.sections.log_artifacts,
        cursor: None,
        offset: None,
        limit: 500,
    })?;
    assert!(artifacts.items.iter().any(|item| matches!(
        item,
        DeltaPageItem::LogArtifact(artifact)
            if artifact.kind == DeltaLogArtifactKind::Checkpoint
                && artifact.raw_encoding == "base64"
    )));
    assert!(artifacts.items.iter().any(|item| matches!(
        item,
        DeltaPageItem::LogArtifact(artifact)
            if artifact.path == "_delta_log/_sidecars/retained-evidence.bin"
                && artifact.observed_bytes.as_str() == "24"
    )));
    let inventory = table.page(DeltaPageRequest {
        parent_reference: root.sections.provider_inventory,
        cursor: None,
        offset: None,
        limit: 500,
    })?;
    assert!(inventory.items.iter().any(|item| matches!(
        item,
        DeltaPageItem::ProviderInventory(entry)
            if entry.path.ends_with("10.checkpoint.parquet")
                && matches!(
                    entry.revision,
                    DeltaInventoryRevision::ObjectMeta {
                        content_sha256: Some(_),
                        ..
                    }
                )
    )));
    table.validate_provider_inventory().await?;
    Ok(())
}

#[tokio::test]
async fn current_selection_and_negative_revision_reject_late_log_objects() -> TestResult {
    let store = Arc::new(InMemory::new());
    let prefix = Path::parse("tenant/current")?;
    upload_directory(&store, &prefix, &fixture_source("table-with-dv-small")).await?;
    let request = || {
        DeltaCurrentObjectStoreOpen::new(
            store.clone(),
            Url::parse("memory:///tenant/current").unwrap(),
            prefix.clone(),
        )
    };

    let selection = select_current_object_store(request()).await?;
    assert_eq!(selection.version().as_str(), "1");
    let table = open_selected_object_store(selection).await?;
    assert_eq!(table.root().bound_version.version.as_str(), "1");

    let selection = select_current_object_store(request()).await?;
    let late = full_path(&prefix, "_delta_log/00000000000000000002.json");
    store
        .put(
            &late,
            PutPayload::from("{\"commitInfo\":{\"timestamp\":1}}\n"),
        )
        .await?;
    assert!(matches!(
        open_selected_object_store(selection).await,
        Err(DeltaOpenError::SelectionDrift { .. })
    ));

    let stable_store = Arc::new(InMemory::new());
    let stable_prefix = Path::parse("tenant/negative")?;
    upload_directory(
        &stable_store,
        &stable_prefix,
        &fixture_source("table-with-dv-small"),
    )
    .await?;
    let table = open_exact_object_store(DeltaExactObjectStoreOpen::new(
        stable_store.clone(),
        Url::parse("memory:///tenant/negative")?,
        stable_prefix.clone(),
        1,
    ))
    .await?;
    stable_store
        .put(
            &full_path(&stable_prefix, "_delta_log/00000000000000000002.json"),
            PutPayload::from("{\"commitInfo\":{\"timestamp\":2}}\n"),
        )
        .await?;
    let error = table.validate_provider_inventory().await.unwrap_err();
    assert!(error.contains("negative Delta revision observation"));
    assert_eq!(table.audit().denied_revision_drifts.as_str(), "1");
    Ok(())
}

#[tokio::test]
async fn frozen_remote_inventory_rejects_changed_or_missing_data_and_deletion_vectors() -> TestResult
{
    let (store, prefix, table) = open_dv_fixture("changed-data").await?;
    assert_eq!(
        query_scalar(&table, "SELECT CAST(SUM(value) AS BIGINT) FROM data").await?,
        36
    );
    let data_path = full_path(&prefix, &inventory_path(&table, DeltaInventoryRole::Data));
    let mut changed = store.get(&data_path).await?.bytes().await?.to_vec();
    changed.push(0);
    store.put(&data_path, PutPayload::from(changed)).await?;
    let error = table.provider().await.unwrap_err().to_string();
    assert!(error.contains("revision check failed before Query"));
    assert_eq!(table.audit().denied_revision_drifts.as_str(), "1");

    let (store, prefix, table) = open_dv_fixture("missing-data").await?;
    let data_path = full_path(&prefix, &inventory_path(&table, DeltaInventoryRole::Data));
    store.delete(&data_path).await?;
    assert!(table.validate_provider_inventory().await.is_err());
    assert_eq!(table.audit().denied_revision_drifts.as_str(), "1");

    let (store, prefix, table) = open_dv_fixture("changed-dv").await?;
    let dv_path = full_path(
        &prefix,
        &inventory_path(&table, DeltaInventoryRole::DeletionVector),
    );
    let mut changed = store.get(&dv_path).await?.bytes().await?.to_vec();
    changed[0] ^= 0xff;
    store.put(&dv_path, PutPayload::from(changed)).await?;
    assert!(table.validate_provider_inventory().await.is_err());
    assert_eq!(table.audit().denied_revision_drifts.as_str(), "1");

    let (store, prefix, table) = open_dv_fixture("missing-dv").await?;
    let dv_path = full_path(
        &prefix,
        &inventory_path(&table, DeltaInventoryRole::DeletionVector),
    );
    store.delete(&dv_path).await?;
    assert!(table.validate_provider_inventory().await.is_err());
    assert_eq!(table.audit().denied_revision_drifts.as_str(), "1");
    Ok(())
}

#[tokio::test]
async fn external_references_and_mismatched_virtual_roots_fail_closed() -> TestResult {
    let store = Arc::new(InMemory::new());
    let prefix = Path::parse("tenant/external")?;
    upload_directory(&store, &prefix, &fixture_source("table-with-dv-small")).await?;
    mutate_json_actions(
        &store,
        &full_path(&prefix, "_delta_log/00000000000000000001.json"),
        |action| {
            if let Some(vector) = action
                .pointer_mut("/add/deletionVector")
                .and_then(Value::as_object_mut)
            {
                vector.insert("storageType".to_owned(), json!("p"));
                vector.insert(
                    "pathOrInlineDv".to_owned(),
                    json!("memory:///outside/foreign.bin"),
                );
                vector.insert("offset".to_owned(), Value::Null);
            }
        },
    )
    .await?;
    assert!(matches!(
        open_exact_object_store(DeltaExactObjectStoreOpen::new(
            store.clone(),
            Url::parse("memory:///tenant/external")?,
            prefix.clone(),
            1,
        ))
        .await,
        Err(DeltaOpenError::ReferencedPath {
            scope: "deletion vector",
            ..
        })
    ));
    assert!(matches!(
        open_exact_object_store(DeltaExactObjectStoreOpen::new(
            store,
            Url::parse("memory:///tenant/other")?,
            prefix,
            1,
        ))
        .await,
        Err(DeltaOpenError::TableRoot(_))
    ));
    Ok(())
}

#[tokio::test]
async fn unsupported_reader_features_and_catalog_managed_remote_tables_fail_closed() -> TestResult {
    let unknown = Arc::new(InMemory::new());
    let unknown_prefix = Path::parse("tenant/unknown-feature")?;
    upload_directory(
        &unknown,
        &unknown_prefix,
        &fixture_source("table-with-dv-small"),
    )
    .await?;
    mutate_json_actions(
        &unknown,
        &full_path(&unknown_prefix, "_delta_log/00000000000000000000.json"),
        |action| {
            for pointer in ["/protocol/readerFeatures", "/protocol/writerFeatures"] {
                if let Some(features) = action.pointer_mut(pointer).and_then(Value::as_array_mut) {
                    features.push(json!("prisenaFutureReaderFeature"));
                }
            }
        },
    )
    .await?;
    assert!(matches!(
        open_exact_object_store(DeltaExactObjectStoreOpen::new(
            unknown,
            Url::parse("memory:///tenant/unknown-feature")?,
            unknown_prefix,
            0,
        ))
        .await,
        Err(DeltaOpenError::UnsupportedReaderFeature(_))
    ));

    let catalog = Arc::new(InMemory::new());
    let catalog_prefix = Path::parse("tenant/catalog")?;
    upload_directory(
        &catalog,
        &catalog_prefix,
        &fixture_source("table-with-dv-small"),
    )
    .await?;
    mutate_json_actions(
        &catalog,
        &full_path(&catalog_prefix, "_delta_log/00000000000000000000.json"),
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
    )
    .await?;
    assert!(matches!(
        open_exact_object_store(DeltaExactObjectStoreOpen::new(
            catalog,
            Url::parse("memory:///tenant/catalog")?,
            catalog_prefix,
            0,
        ))
        .await,
        Err(DeltaOpenError::CatalogManaged)
    ));
    Ok(())
}

#[tokio::test]
async fn guarded_remote_store_denies_every_mutation_without_touching_the_caller_store() -> TestResult
{
    let (caller_store, prefix, table) = open_dv_fixture("mutations").await?;
    let target = full_path(&prefix, "forbidden.bin");
    assert!(
        table
            .store
            .put(&target, PutPayload::from("forbidden"))
            .await
            .is_err()
    );
    assert!(table.store.put_multipart(&target).await.is_err());
    assert!(table.store.delete(&target).await.is_err());
    let source = full_path(&prefix, &inventory_path(&table, DeltaInventoryRole::Data));
    assert!(table.store.copy(&source, &target).await.is_err());
    assert!(table.store.rename(&source, &target).await.is_err());
    assert!(matches!(
        caller_store.head(&target).await,
        Err(object_store::Error::NotFound { .. })
    ));
    assert_eq!(table.audit().denied_mutations.as_str(), "5");
    assert!(table.validate_provider_inventory().await.is_err());
    Ok(())
}
