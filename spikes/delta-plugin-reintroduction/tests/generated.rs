//! Deterministic fixtures supplement the immutable official fixture matrix.

use std::collections::HashMap;
use std::error::Error;
use std::sync::Arc;

use arrow_array::{Array, ArrayRef, Int32Array, RecordBatch, StringArray, StructArray};
use arrow_schema::{DataType, Field, Fields, Schema};
use datafusion::prelude::SessionContext;
use object_store::{ObjectStoreExt, memory::InMemory, path::Path};
use parquet::arrow::ArrowWriter;
use prisena_delta_plugin_route_spike::ReadOnlyAuditStore;
use serde_json::{Value, json};
use url::Url;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

fn parquet_bytes(batch: &RecordBatch) -> TestResult<Vec<u8>> {
    let mut writer = ArrowWriter::try_new(Vec::new(), batch.schema(), None)?;
    writer.write(batch)?;
    Ok(writer.into_inner()?)
}

async fn commit(store: &InMemory, version: u64, actions: &[Value]) -> TestResult {
    let mut bytes = actions
        .iter()
        .map(serde_json::to_string)
        .collect::<Result<Vec<_>, _>>()?
        .join("\n");
    bytes.push('\n');
    store
        .put(
            &Path::from(format!("_delta_log/{version:020}.json")),
            bytes.into(),
        )
        .await?;
    Ok(())
}

async fn query(store: Arc<InMemory>, version: u64, sql: &str) -> TestResult<Vec<RecordBatch>> {
    let audit = Arc::new(ReadOnlyAuditStore::new(store));
    let location = Url::parse("memory:///")?;
    let table = deltalake::DeltaTableBuilder::from_url(location.clone())?
        .with_storage_backend(audit.clone(), location)
        .with_version(version)
        .load()
        .await?;
    let context = SessionContext::new();
    context.register_table("data", table.table_provider().await?)?;
    let batches = context.sql(sql).await?.collect().await?;
    assert_eq!(audit.denied_mutations(), 0);
    Ok(batches)
}

fn metadata(schema: Value, configuration: Value) -> Value {
    json!({"metaData": {
        "id": "e686ef5a-1c47-4e6b-85c6-7dfa46a97f4a",
        "format": {"provider": "parquet", "options": {}},
        "schemaString": schema.to_string(),
        "partitionColumns": [],
        "configuration": configuration,
        "createdTime": 1
    }})
}

fn add(path: &str, bytes: usize, rows: usize) -> Value {
    json!({"add": {
        "path": path, "partitionValues": {}, "size": bytes,
        "modificationTime": 1, "dataChange": true,
        "stats": json!({"numRecords": rows}).to_string()
    }})
}

#[tokio::test]
async fn additive_schema_evolution_keeps_nulls_and_exact_versions() -> TestResult {
    let store = Arc::new(InMemory::new());
    for version in 0..=2 {
        let mut fields = vec![Field::new("id", DataType::Int32, false)];
        let mut columns = vec![Arc::new(Int32Array::from(vec![version as i32 + 1])) as ArrayRef];
        let mut delta_fields =
            vec![json!({"name":"id", "type":"integer", "nullable":false, "metadata":{}})];
        if version > 0 {
            fields.push(Field::new("label", DataType::Utf8, true));
            columns.push(Arc::new(StringArray::from(vec![if version == 1 {
                "Ada"
            } else {
                "Lin"
            }])) as ArrayRef);
            delta_fields
                .push(json!({"name":"label", "type":"string", "nullable":true, "metadata":{}}));
        }
        let batch = RecordBatch::try_new(Arc::new(Schema::new(fields)), columns)?;
        let bytes = parquet_bytes(&batch)?;
        let path = format!("part-{version}.parquet");
        let length = bytes.len();
        store.put(&Path::from(path.clone()), bytes.into()).await?;
        let mut actions = Vec::new();
        if version == 0 {
            actions.push(json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}));
        }
        actions.push(metadata(
            json!({"type":"struct","fields":delta_fields}),
            json!({}),
        ));
        actions.push(add(&path, length, 1));
        commit(&store, version, &actions).await?;
    }
    for version in 0..=2 {
        let batches = query(store.clone(), version, "SELECT id FROM data ORDER BY id").await?;
        let ids: Vec<i32> = batches
            .iter()
            .flat_map(|batch| {
                batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int32Array>()
                    .unwrap()
                    .values()
                    .to_vec()
            })
            .collect();
        assert_eq!(ids, (1..=version as i32 + 1).collect::<Vec<_>>());
    }
    let batches = query(store, 2, "SELECT label FROM data ORDER BY id").await?;
    let labels: Vec<Option<String>> = batches
        .iter()
        .flat_map(|batch| {
            let values = batch.column(0);
            (0..values.len())
                .map(|index| {
                    (!values.is_null(index)).then(|| {
                        datafusion::arrow::util::display::array_value_to_string(
                            values.as_ref(),
                            index,
                        )
                        .unwrap()
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(
        labels,
        [None, Some("Ada".to_owned()), Some("Lin".to_owned())]
    );
    Ok(())
}

#[tokio::test]
async fn id_mapping_resolves_nested_physical_names_and_field_ids() -> TestResult {
    let field_id = |value: i32| HashMap::from([("PARQUET:field_id".to_owned(), value.to_string())]);
    let nested = Fields::from(vec![
        Field::new("col-name", DataType::Utf8, true).with_metadata(field_id(3)),
    ]);
    let schema = Arc::new(Schema::new(vec![
        Field::new("col-id", DataType::Int32, false).with_metadata(field_id(1)),
        Field::new("col-profile", DataType::Struct(nested.clone()), true)
            .with_metadata(field_id(2)),
    ]));
    let profile = StructArray::new(
        nested,
        vec![Arc::new(StringArray::from(vec!["Ada", "Lin"]))],
        None,
    );
    let batch = RecordBatch::try_new(
        schema,
        vec![
            Arc::new(Int32Array::from(vec![1, 2])) as ArrayRef,
            Arc::new(profile) as ArrayRef,
        ],
    )?;
    let bytes = parquet_bytes(&batch)?;
    let length = bytes.len();
    let store = Arc::new(InMemory::new());
    store
        .put(&Path::from("id-nested.parquet"), bytes.into())
        .await?;
    commit(&store, 0, &[
        json!({"protocol":{"minReaderVersion":2,"minWriterVersion":5}}),
        metadata(json!({"type":"struct","fields":[
            {"name":"id","type":"integer","nullable":false,"metadata":{"delta.columnMapping.id":1,"delta.columnMapping.physicalName":"col-id"}},
            {"name":"profile","type":{"type":"struct","fields":[
                {"name":"name","type":"string","nullable":true,"metadata":{"delta.columnMapping.id":3,"delta.columnMapping.physicalName":"col-name"}}
            ]},"nullable":true,"metadata":{"delta.columnMapping.id":2,"delta.columnMapping.physicalName":"col-profile"}}
        ]}),json!({"delta.columnMapping.mode":"id","delta.columnMapping.maxColumnId":"3"})),
        add("id-nested.parquet",length,2),
    ]).await?;
    let batches = query(
        store,
        0,
        "SELECT id, profile.name AS name FROM data ORDER BY id",
    )
    .await?;
    let rows: Vec<(i32, String)> = batches
        .iter()
        .flat_map(|batch| {
            let ids = batch
                .column(0)
                .as_any()
                .downcast_ref::<Int32Array>()
                .unwrap();
            let names = batch.column(1);
            (0..batch.num_rows())
                .map(|index| {
                    (
                        ids.value(index),
                        datafusion::arrow::util::display::array_value_to_string(
                            names.as_ref(),
                            index,
                        )
                        .unwrap(),
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(rows, [(1, "Ada".to_owned()), (2, "Lin".to_owned())]);
    Ok(())
}
