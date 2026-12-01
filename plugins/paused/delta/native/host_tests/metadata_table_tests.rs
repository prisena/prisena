//! The SQL metadata tables beside a row-admitted Delta Session's `data`
//! (ADR-0234): read from the retained inspection with no source read, paid
//! from the Query's original P, stated by Open and named by the Run.

use std::fs::File;
use std::time::Duration;

use datafusion::arrow::array::{
    Array, BooleanArray, StringArray, TimestampMillisecondArray, UInt64Array,
};
use datafusion::arrow::datatypes::{DataType, TimeUnit};
use datafusion::arrow::record_batch::RecordBatch;
use prisena_format_plugin_contract::grpc_wire::JobState;
use prisena_plugin_harness::{decode_frame, state};
use serde_json::json;

use super::super::fixtures::COMMIT_TIME;
use super::{hosted, open_normal, parent, release, values, zero};
use crate::host_query_tests::plugin_test_support::failure_code;

fn column<'a, T: 'static>(batches: &'a [RecordBatch], name: &str) -> Vec<&'a T> {
    batches
        .iter()
        .map(|batch| {
            batch
                .column_by_name(name)
                .unwrap()
                .as_any()
                .downcast_ref::<T>()
                .unwrap()
        })
        .collect()
}
fn counts(batches: &[RecordBatch], name: &str) -> Vec<Option<u64>> {
    column::<UInt64Array>(batches, name)
        .into_iter()
        .flat_map(|array| array.iter())
        .collect()
}
fn texts(batches: &[RecordBatch], name: &str) -> Vec<Option<String>> {
    column::<StringArray>(batches, name)
        .into_iter()
        .flat_map(|array| array.iter().map(|value| value.map(str::to_owned)))
        .collect()
}
fn flags(batches: &[RecordBatch], name: &str) -> Vec<Option<bool>> {
    column::<BooleanArray>(batches, name)
        .into_iter()
        .flat_map(|array| array.iter())
        .collect()
}
fn instants(batches: &[RecordBatch], name: &str) -> Vec<Option<i64>> {
    let arrays = column::<TimestampMillisecondArray>(batches, name);
    for array in &arrays {
        assert_eq!(
            array.data_type(),
            &DataType::Timestamp(TimeUnit::Millisecond, Some("UTC".into()))
        );
    }
    arrays.into_iter().flat_map(|array| array.iter()).collect()
}

#[test]
fn delta_metadata_tables_read_the_retained_log_beside_data_and_retire_their_payments() {
    let Some(root) = parent(
        concat!(
            module_path!(),
            "::delta_metadata_tables_read_the_retained_log_beside_data_and_retire_their_payments"
        ),
        "metadata",
    ) else {
        return;
    };
    let size = std::fs::metadata(root.join("part.parquet")).unwrap().len();
    let (h, o) = hosted();
    let (session, document) = open_normal(&h, &root, "metadata-source");
    // Open states the tables the Query registers, column for column.
    let stated = document
        .overview
        .query_tables
        .iter()
        .map(|table| (table.name.as_str(), table.columns.join(",")))
        .collect::<Vec<_>>();
    assert_eq!(
        stated,
        [
            (
                "files",
                "file,path,added_version,declared_bytes,declared_records,modification_time,\
                 data_change,deletion_vector,num_partition_values"
                    .to_owned()
            ),
            (
                "tombstones",
                "tombstone,path,deletion_timestamp,data_change,declared_bytes,\
                 declared_records,deletion_vector,origin,origin_version"
                    .to_owned()
            ),
            (
                "history",
                "version,commit_timestamp,operation,add_actions,remove_actions,\
                 metadata_actions,protocol_actions,cdc_actions"
                    .to_owned()
            ),
        ]
    );

    let frame = h.function_query("delta.query", &session, "SELECT * FROM files");
    let (header, _, batches) = decode_frame(&frame);
    assert_eq!(header["tables"], json!(["files"]));
    assert_eq!(counts(&batches, "file"), [Some(0)]);
    assert_eq!(texts(&batches, "path"), [Some("part.parquet".to_owned())]);
    assert_eq!(counts(&batches, "added_version"), [Some(1)]);
    assert_eq!(counts(&batches, "declared_bytes"), [Some(size)]);
    // The log declares no stats, so no record count.
    assert_eq!(counts(&batches, "declared_records"), [None]);
    assert_eq!(
        instants(&batches, "modification_time"),
        [Some(COMMIT_TIME + 1000)]
    );
    assert_eq!(flags(&batches, "data_change"), [Some(true)]);
    assert_eq!(flags(&batches, "deletion_vector"), [Some(false)]);
    assert_eq!(counts(&batches, "num_partition_values"), [Some(1)]);
    drop(batches);
    zero(&o);

    let frame = h.function_query("delta.query", &session, "SELECT * FROM tombstones");
    let (_, _, batches) = decode_frame(&frame);
    assert_eq!(counts(&batches, "tombstone"), [Some(0)]);
    assert_eq!(texts(&batches, "path"), [Some("part-0.parquet".to_owned())]);
    assert_eq!(
        instants(&batches, "deletion_timestamp"),
        [Some(COMMIT_TIME + 1000)]
    );
    assert_eq!(flags(&batches, "data_change"), [Some(true)]);
    assert_eq!(counts(&batches, "declared_bytes"), [Some(size)]);
    assert_eq!(texts(&batches, "origin"), [Some("json".to_owned())]);
    assert_eq!(counts(&batches, "origin_version"), [Some(1)]);
    drop(batches);
    zero(&o);

    let frame = h.function_query(
        "delta.query",
        &session,
        "SELECT * FROM history ORDER BY version",
    );
    let (_, _, batches) = decode_frame(&frame);
    assert_eq!(counts(&batches, "version"), [Some(0), Some(1)]);
    assert_eq!(
        instants(&batches, "commit_timestamp"),
        [Some(COMMIT_TIME), Some(COMMIT_TIME + 1000)]
    );
    assert_eq!(
        texts(&batches, "operation"),
        [Some("WRITE".to_owned()), Some("DELETE".to_owned())]
    );
    assert_eq!(counts(&batches, "add_actions"), [Some(1), Some(1)]);
    assert_eq!(counts(&batches, "remove_actions"), [Some(0), Some(1)]);
    assert_eq!(counts(&batches, "metadata_actions"), [Some(1), Some(0)]);
    assert_eq!(counts(&batches, "protocol_actions"), [Some(1), Some(0)]);
    assert_eq!(counts(&batches, "cdc_actions"), [Some(0), Some(0)]);
    drop(batches);
    zero(&o);

    // A table joins `data`, and a self join scans one table twice.
    let frame = h.function_query(
        "delta.query",
        &session,
        "SELECT f.path, COUNT(*) AS n FROM data CROSS JOIN files f GROUP BY f.path",
    );
    let (header, _, batches) = decode_frame(&frame);
    let mut read = header["tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|table| table.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    read.sort();
    assert_eq!(read, ["data", "files"]);
    assert_eq!(values(&batches, 1), [601]);
    drop(batches);
    zero(&o);
    let frame = h.function_query(
        "delta.query",
        &session,
        "SELECT COUNT(*) AS n FROM history a JOIN history b ON a.version <= b.version",
    );
    let (_, _, batches) = decode_frame(&frame);
    assert_eq!(values(&batches, 0), [3]);
    drop(batches);
    zero(&o);

    // A statement that reads only a metadata table still binds `data`'s
    // source, so a changed data file refuses it; a new Open reads again.
    let data = root.join("part.parquet");
    let modified = File::open(&data)
        .unwrap()
        .metadata()
        .unwrap()
        .modified()
        .unwrap();
    File::options()
        .write(true)
        .open(&data)
        .unwrap()
        .set_modified(modified + Duration::from_secs(1))
        .unwrap();
    let query = h.submit_function_query("delta.query", &session, "SELECT COUNT(*) FROM files");
    let failed = h.wait_terminal(&query);
    assert_eq!(state(&failed), JobState::Failed);
    assert_eq!(failure_code(&failed).as_deref(), Some("sourceChanged"));
    assert!(failed.result.is_none());
    zero(&o);
    release(&h, &session, &root);
    let (session, _) = open_normal(&h, &root, "metadata-reopened");
    let frame = h.function_query("delta.query", &session, "SELECT COUNT(*) AS n FROM files");
    let (_, _, batches) = decode_frame(&frame);
    assert_eq!(values(&batches, 0), [1]);
    drop(batches);
    zero(&o);
    release(&h, &session, &root);
}
