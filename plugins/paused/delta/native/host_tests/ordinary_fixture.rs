//! Existing ordinary-success writer-only fixture; no adapter, policy or account.

use std::path::Path;
use std::sync::Arc;

use datafusion::arrow::array::{BinaryArray, BooleanArray, Int32Array, Int64Array, StringArray};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::parquet::arrow::ArrowWriter;
use datafusion::parquet::basic::Compression;
use datafusion::parquet::file::properties::WriterProperties;
use serde_json::{Value as Json, json};

use super::fixtures::{COMMIT_TIME, ndjson};

#[cfg(feature = "query")]
pub(crate) const FILTERED_AGGREGATE: &str = "SELECT COUNT(*) AS pairs, SUM((a.id + b.value) % 17) AS total FROM data a CROSS JOIN generate_series(0, 20000) b(value) WHERE a.id >= 0 AND a.id <= 600";
#[cfg(feature = "query")]
pub(crate) const RESIDUAL_ROWS: &str =
    "SELECT id, label FROM data WHERE id >= 100 AND id < 150 ORDER BY id";

pub(crate) fn fixture(root: &Path, case: &str) {
    std::fs::create_dir_all(root.join("_delta_log")).unwrap();
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, false),
        Field::new("label", DataType::Utf8, true),
        Field::new("payload", DataType::Binary, true),
        Field::new("enabled", DataType::Boolean, true),
        Field::new("narrow", DataType::Int32, true),
    ]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(Int64Array::from_iter_values(0..601)),
            Arc::new(StringArray::from_iter((0..601).map(|n| {
                if n % 7 == 0 {
                    None
                } else if case == "preview-pilot" && n < 100 {
                    Some("🐙".repeat(4200))
                } else {
                    Some(format!("row-{n} · 真实"))
                }
            }))),
            Arc::new(BinaryArray::from_iter((0i64..601).map(|n| {
                if n % 11 == 0 {
                    None
                } else if n == 3 {
                    Some(vec![0xab; 5000])
                } else {
                    Some(n.to_le_bytes().to_vec())
                }
            }))),
            Arc::new(BooleanArray::from_iter((0..601).map(|n| Some(n % 2 == 0)))),
            Arc::new(Int32Array::from_iter_values(0..601)),
        ],
    )
    .unwrap();
    let mut bytes = Vec::new();
    {
        let properties = WriterProperties::builder().set_max_row_group_row_count(Some(61));
        let properties = if case == "preview-pilot" {
            properties.set_compression(Compression::SNAPPY)
        } else {
            properties
        };
        let mut writer =
            ArrowWriter::try_new(&mut bytes, schema, Some(properties.build())).unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
    }
    std::fs::write(root.join("part.parquet"), &bytes).unwrap();
    let schema=json!({"type":"struct","fields":[{"name":"id","type":"long","nullable":false,"metadata":{}},{"name":"label","type":"string","nullable":true,"metadata":{}},{"name":"payload","type":"binary","nullable":true,"metadata":{}},{"name":"enabled","type":"boolean","nullable":true,"metadata":{}},{"name":"narrow","type":"integer","nullable":true,"metadata":{}},{"name":"region","type":"string","nullable":true,"metadata":{}}]}).to_string();
    let configuration = if case == "unsupported" {
        json!({"unadmitted.property":"retained"})
    } else {
        json!({})
    };
    let mut actions = vec![
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
        json!({"metaData":{"id":"11111111-2222-4333-8444-555555555555","format":{"provider":"parquet","options":{}},"schemaString":schema,"partitionColumns":["region"],"configuration":configuration}}),
    ];
    if case == "metadata" {
        metadata_history(root, &bytes, actions);
        return;
    }
    let count = if case == "over-add-cap" { 17 } else { 1 };
    for n in 0..count {
        let path = if n == 0 {
            "part.parquet".to_owned()
        } else {
            let path = format!("part-{n}.parquet");
            std::fs::write(root.join(&path), &bytes).unwrap();
            path
        };
        actions.push(json!({"add":{"path":path,"size":bytes.len(),"modificationTime":COMMIT_TIME,"dataChange":true,"partitionValues":{"region":"east"}}}));
    }
    std::fs::write(
        root.join("_delta_log/00000000000000000000.json"),
        ndjson(&actions),
    )
    .unwrap();
    if case == "unsupported" {
        fixture(&root.join("over-add-cap"), "over-add-cap");
    }
}

/// Two commits for the metadata tables: Version 0 writes `part-0.parquet`,
/// and Version 1 removes it and adds `part.parquet`, each with commitInfo.
/// The table's rows are the one active Add's, as in the normal case.
fn metadata_history(root: &Path, bytes: &[u8], mut first: Vec<Json>) {
    std::fs::write(root.join("part-0.parquet"), bytes).unwrap();
    first.push(json!({"add":{"path":"part-0.parquet","size":bytes.len(),"modificationTime":COMMIT_TIME,"dataChange":true,"partitionValues":{"region":"east"}}}));
    first.push(json!({"commitInfo":{"timestamp":COMMIT_TIME,"operation":"WRITE"}}));
    std::fs::write(
        root.join("_delta_log/00000000000000000000.json"),
        ndjson(&first),
    )
    .unwrap();
    let second = [
        json!({"commitInfo":{"timestamp":COMMIT_TIME + 1000,"operation":"DELETE"}}),
        json!({"remove":{"path":"part-0.parquet","deletionTimestamp":COMMIT_TIME + 1000,"dataChange":true,"size":bytes.len(),"partitionValues":{"region":"east"}}}),
        json!({"add":{"path":"part.parquet","size":bytes.len(),"modificationTime":COMMIT_TIME + 1000,"dataChange":true,"partitionValues":{"region":"east"}}}),
    ];
    std::fs::write(
        root.join("_delta_log/00000000000000000001.json"),
        ndjson(&second),
    )
    .unwrap();
}
