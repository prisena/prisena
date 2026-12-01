//! Deterministic writer-only checkpoint sources. No stock Parquet reader is
//! used: every generated source is decoded only by the application's checked
//! metadata path when a real Host test opens it.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use datafusion::arrow::array::builder::{ListBuilder, MapBuilder, MapFieldNames, StringBuilder};
use datafusion::arrow::array::{
    Array, ArrayRef, BooleanArray, Int32Array, Int64Array, StringArray, StructArray,
};
use datafusion::arrow::buffer::NullBuffer;
use datafusion::arrow::datatypes::{DataType, Field, Fields, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::parquet::arrow::ArrowWriter;
use datafusion::parquet::basic::{Compression, Encoding};
use datafusion::parquet::file::properties::{WriterProperties, WriterVersion};
use serde_json::{Value as Json, json};

use super::fixtures::{
    CHECKPOINT_FIXTURE_NAME, COMMIT_TIME, NEXT_SOURCE, Source, add, metadata, ndjson, parquet,
};
use crate::host_query_tests::plugin_test_support::RECORDED_MODIFIED_MILLIS;

pub(super) const CLASSIC: &str = "_delta_log/00000000000000000008.checkpoint.parquet";
pub(super) const JSON_ROOT: &str =
    "_delta_log/00000000000000000008.checkpoint.11111111-2222-4333-8444-555555555555.json";
pub(super) const PARQUET_ROOT: &str =
    "_delta_log/00000000000000000008.checkpoint.11111111-2222-4333-8444-555555555555.parquet";
pub(super) const FIRST_PART: &str =
    "_delta_log/00000000000000000008.checkpoint.0000000001.0000000002.parquet";
pub(super) const SECOND_PART: &str =
    "_delta_log/00000000000000000008.checkpoint.0000000002.0000000002.parquet";
pub(super) const SIDECAR: &str = "_delta_log/_sidecars/state.parquet";
pub(super) const TAIL: &str = "_delta_log/00000000000000000009.json";
pub(super) const LONG_TAG_FRAGMENT: &str = "checkpoint·证据";

#[derive(Clone, Copy, Debug)]
pub(crate) enum Topology {
    Classic,
    Multipart,
    JsonSidecar,
    ParquetSidecar,
    UuidInline,
    ClassicV2,
}

fn object<'a>(action: &'a Json, name: &str) -> Option<&'a Json> {
    action.get(name)
}
fn strings(objects: &[Option<&Json>], field: &str) -> ArrayRef {
    Arc::new(StringArray::from(
        objects
            .iter()
            .map(|o| o.and_then(|o| o.get(field)).and_then(Json::as_str))
            .collect::<Vec<_>>(),
    ))
}
fn signed(objects: &[Option<&Json>], field: &str) -> ArrayRef {
    Arc::new(Int64Array::from(
        objects
            .iter()
            .map(|o| o.and_then(|o| o.get(field)).and_then(Json::as_i64))
            .collect::<Vec<_>>(),
    ))
}
fn integer(objects: &[Option<&Json>], field: &str) -> ArrayRef {
    Arc::new(Int32Array::from(
        objects
            .iter()
            .map(|o| {
                o.and_then(|o| o.get(field))
                    .and_then(Json::as_i64)
                    .map(|n| i32::try_from(n).unwrap())
            })
            .collect::<Vec<_>>(),
    ))
}
fn booleans(objects: &[Option<&Json>], field: &str) -> ArrayRef {
    Arc::new(BooleanArray::from(
        objects
            .iter()
            .map(|o| o.and_then(|o| o.get(field)).and_then(Json::as_bool))
            .collect::<Vec<_>>(),
    ))
}
fn maps(objects: &[Option<&Json>], field: &str) -> ArrayRef {
    let mut builder = MapBuilder::new(
        Some(MapFieldNames {
            entry: "key_value".into(),
            key: "key".into(),
            value: "value".into(),
        }),
        StringBuilder::new(),
        StringBuilder::new(),
    );
    for object in objects {
        if let Some(values) = object.and_then(|o| o.get(field)).and_then(Json::as_object) {
            // serde_json's map graph cannot affect the physical fixture order.
            let ordered = values.iter().collect::<BTreeMap<_, _>>();
            for (key, value) in ordered {
                builder.keys().append_value(key);
                builder.values().append_option(value.as_str());
            }
            builder.append(true).unwrap();
        } else {
            builder.append(false).unwrap();
        }
    }
    Arc::new(builder.finish())
}
fn lists(objects: &[Option<&Json>], field: &str) -> ArrayRef {
    let mut builder = ListBuilder::new(StringBuilder::new()).with_field(Field::new(
        "element",
        DataType::Utf8,
        true,
    ));
    for object in objects {
        if let Some(values) = object.and_then(|o| o.get(field)).and_then(Json::as_array) {
            for value in values {
                builder.values().append_value(value.as_str().unwrap());
            }
            builder.append(true);
        } else {
            builder.append(false);
        }
    }
    Arc::new(builder.finish())
}
fn structure(objects: &[Option<&Json>], columns: Vec<(&str, ArrayRef)>) -> ArrayRef {
    let fields = Fields::from(
        columns
            .iter()
            .map(|(name, array)| Field::new(*name, array.data_type().clone(), true))
            .collect::<Vec<_>>(),
    );
    Arc::new(StructArray::new(
        fields,
        columns.into_iter().map(|(_, array)| array).collect(),
        Some(NullBuffer::from(
            objects.iter().map(Option::is_some).collect::<Vec<_>>(),
        )),
    ))
}
fn action_array(actions: &[Json], kind: &str) -> ArrayRef {
    let objects = actions.iter().map(|a| object(a, kind)).collect::<Vec<_>>();
    let o = &objects;
    let columns = match kind {
        "protocol" => vec![
            ("minReaderVersion", integer(o, "minReaderVersion")),
            ("minWriterVersion", integer(o, "minWriterVersion")),
            ("readerFeatures", lists(o, "readerFeatures")),
            ("writerFeatures", lists(o, "writerFeatures")),
        ],
        "metaData" => {
            let formats = o
                .iter()
                .map(|o| o.and_then(|o| o.get("format")))
                .collect::<Vec<_>>();
            vec![
                ("id", strings(o, "id")),
                ("name", strings(o, "name")),
                ("description", strings(o, "description")),
                (
                    "format",
                    structure(
                        &formats,
                        vec![
                            ("provider", strings(&formats, "provider")),
                            ("options", maps(&formats, "options")),
                        ],
                    ),
                ),
                ("schemaString", strings(o, "schemaString")),
                ("partitionColumns", lists(o, "partitionColumns")),
                ("configuration", maps(o, "configuration")),
                ("createdTime", signed(o, "createdTime")),
            ]
        }
        "add" => {
            let parsed = o
                .iter()
                .map(|o| o.and_then(|o| o.get("stats_parsed")))
                .collect::<Vec<_>>();
            vec![
                ("path", strings(o, "path")),
                ("partitionValues", maps(o, "partitionValues")),
                ("size", signed(o, "size")),
                ("modificationTime", signed(o, "modificationTime")),
                ("dataChange", booleans(o, "dataChange")),
                ("stats", strings(o, "stats")),
                ("tags", maps(o, "tags")),
                (
                    "stats_parsed",
                    structure(&parsed, vec![("numRecords", signed(&parsed, "numRecords"))]),
                ),
            ]
        }
        "remove" => vec![
            ("path", strings(o, "path")),
            ("deletionTimestamp", signed(o, "deletionTimestamp")),
            ("dataChange", booleans(o, "dataChange")),
        ],
        "txn" => vec![
            ("appId", strings(o, "appId")),
            ("version", signed(o, "version")),
            ("lastUpdated", signed(o, "lastUpdated")),
        ],
        "domainMetadata" => vec![
            ("domain", strings(o, "domain")),
            ("configuration", strings(o, "configuration")),
            ("removed", booleans(o, "removed")),
        ],
        "checkpointMetadata" => vec![("version", signed(o, "version")), ("tags", maps(o, "tags"))],
        "sidecar" => vec![
            ("path", strings(o, "path")),
            ("sizeInBytes", signed(o, "sizeInBytes")),
            ("modificationTime", signed(o, "modificationTime")),
            ("tags", maps(o, "tags")),
        ],
        _ => panic!("fixture writer action {kind}"),
    };
    structure(o, columns)
}
fn canonical(value: Json) -> Json {
    match value {
        Json::Object(values) => Json::Object(
            values
                .into_iter()
                .collect::<BTreeMap<_, _>>()
                .into_iter()
                .map(|(name, value)| (name, canonical(value)))
                .collect(),
        ),
        Json::Array(values) => Json::Array(values.into_iter().map(canonical).collect()),
        other => other,
    }
}
fn canonical_action(mut action: Json) -> Json {
    // These two fields contain serialized JSON, not nested JSON values.
    for (kind, field) in [("metaData", "schemaString"), ("add", "stats")] {
        if let Some(object) = action.get_mut(kind)
            && let Some(text) = object.get(field).and_then(Json::as_str)
        {
            object[field] = json!(canonical(serde_json::from_str(text).unwrap()).to_string());
        }
    }
    canonical(action)
}
fn json_lines(actions: &[Json]) -> Vec<u8> {
    ndjson(
        &actions
            .iter()
            .cloned()
            .map(canonical_action)
            .collect::<Vec<_>>(),
    )
}
pub(crate) fn checkpoint_bytes(actions: &[Json], compression: Compression) -> Vec<u8> {
    let actions = actions
        .iter()
        .cloned()
        .map(canonical_action)
        .collect::<Vec<_>>();
    let kinds = [
        "protocol",
        "metaData",
        "add",
        "remove",
        "txn",
        "domainMetadata",
        "checkpointMetadata",
        "sidecar",
    ];
    let columns = kinds
        .iter()
        .filter(|kind| actions.iter().any(|a| a.get(**kind).is_some()))
        .map(|kind| (*kind, action_array(&actions, kind)))
        .collect::<Vec<_>>();
    let schema = Arc::new(Schema::new(
        columns
            .iter()
            .map(|(name, array)| Field::new(*name, array.data_type().clone(), true))
            .collect::<Vec<_>>(),
    ));
    let batch = RecordBatch::try_new(
        Arc::clone(&schema),
        columns.into_iter().map(|(_, array)| array).collect(),
    )
    .unwrap();
    let properties = WriterProperties::builder()
        .set_created_by("prisena Delta P3b checkpoint fixture".into())
        .set_writer_version(WriterVersion::PARQUET_1_0)
        .set_compression(compression)
        .set_dictionary_enabled(true)
        .set_encoding(Encoding::PLAIN)
        .set_max_row_group_row_count(Some(3))
        .build();
    let mut bytes = Vec::new();
    {
        let mut writer = ArrowWriter::try_new(&mut bytes, schema, Some(properties)).unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
    }
    bytes
}

fn protocol(v2: bool) -> Json {
    if v2 {
        json!({"protocol":{"minReaderVersion":3,"minWriterVersion":7,"readerFeatures":["v2Checkpoint"],"writerFeatures":["v2Checkpoint","domainMetadata"]}})
    } else {
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}})
    }
}
fn checkpoint_metadata() -> Json {
    json!({"checkpointMetadata":{"version":8,"tags":{"fixture":"local-read-only","purpose":"actual checkpoint metadata"}}})
}
pub(super) fn sidecar_action(size: usize) -> Json {
    json!({"sidecar":{"path":"state.parquet","sizeInBytes":size,"modificationTime":COMMIT_TIME+8000,"tags":{"fixture":"file actions only"}}})
}
fn base_actions(base: &[u8], v2: bool) -> Vec<Json> {
    let mut metadata = metadata(true);
    metadata["metaData"]["name"] = json!("Local Delta checkpoint metadata");
    metadata["metaData"]["description"] =
        json!("Version 8 checkpoint with immutable metadata evidence and Version 9 JSON tail");
    let mut base_add = add("region=east/part-base.parquet", base.len(), "east", 2, 1, 2);
    // An actual encoded value makes the uncompressed metadata member span
    // multiple Bytes windows; never pad a Parquet file after its footer.
    let long_tag = LONG_TAG_FRAGMENT.repeat(1200);
    assert!(long_tag.is_char_boundary(16 * 1024));
    base_add["add"]["tags"] = json!({"fixture.sidecarLongValue":long_tag});
    base_add["add"]["stats_parsed"] = json!({"numRecords":2});
    vec![
        protocol(v2),
        metadata,
        base_add,
        json!({"remove":{"path":"region=east/part-retired.parquet","deletionTimestamp":COMMIT_TIME+7000,"dataChange":false}}),
        json!({"txn":{"appId":"fixture-writer","version":-1,"lastUpdated":COMMIT_TIME+8000}}),
        json!({"domainMetadata":{"domain":"fixture-domain","configuration":"{\"phase\":\"base\"}","removed":false}}),
    ]
}
pub(super) fn fixture_files(topology: Topology, tail: bool) -> BTreeMap<String, Vec<u8>> {
    let base = parquet(&[1, 2], "east", true);
    let current = parquet(&[3, 4, 5], "west", true);
    let v2 = !matches!(topology, Topology::Classic | Topology::Multipart);
    let state = base_actions(&base, v2);
    let mut files = BTreeMap::from([
        ("region=east/part-base.parquet".into(), base),
        ("region=west/part-tail.parquet".into(), current.clone()),
    ]);
    match topology {
        Topology::Classic => {
            files.insert(
                CLASSIC.into(),
                checkpoint_bytes(&state, Compression::SNAPPY),
            );
        }
        Topology::Multipart => {
            files.insert(
                FIRST_PART.into(),
                checkpoint_bytes(&state[..3], Compression::SNAPPY),
            );
            files.insert(
                SECOND_PART.into(),
                checkpoint_bytes(&state[3..], Compression::SNAPPY),
            );
        }
        Topology::JsonSidecar | Topology::ParquetSidecar => {
            let sidecar = checkpoint_bytes(&state[2..4], Compression::UNCOMPRESSED);
            assert!(sidecar.len() > 16 * 1024 && sidecar.len() <= 1024 * 1024);
            let root = vec![
                checkpoint_metadata(),
                state[0].clone(),
                state[1].clone(),
                state[4].clone(),
                state[5].clone(),
                sidecar_action(sidecar.len()),
            ];
            let (path, bytes) = if matches!(topology, Topology::JsonSidecar) {
                (JSON_ROOT, json_lines(&root))
            } else {
                (PARQUET_ROOT, checkpoint_bytes(&root, Compression::SNAPPY))
            };
            files.insert(path.into(), bytes);
            files.insert(SIDECAR.into(), sidecar);
        }
        Topology::UuidInline | Topology::ClassicV2 => {
            let mut root = vec![checkpoint_metadata()];
            root.extend(state);
            files.insert(
                if matches!(topology, Topology::UuidInline) {
                    PARQUET_ROOT
                } else {
                    CLASSIC
                }
                .into(),
                checkpoint_bytes(&root, Compression::SNAPPY),
            );
        }
    }
    if tail {
        files.insert(TAIL.into(), json_lines(&[
            add("region=west/part-tail.parquet", current.len(), "west", 3, 3, 5),
            json!({"txn":{"appId":"fixture-writer","version":-2,"lastUpdated":COMMIT_TIME+9000}}),
            json!({"domainMetadata":{"domain":"fixture-domain","configuration":"{\"phase\":\"removed\"}","removed":true}}),
            json!({"commitInfo":{"timestamp":COMMIT_TIME+9000,"operation":"WRITE","operationParameters":{"mode":"Append"}}}),
        ]));
    }
    files
}
pub(super) fn write_files(root: &Path, expected: &BTreeMap<String, Vec<u8>>) {
    if root.exists() {
        for (relative, bytes) in expected {
            let path = root.join(relative);
            let meta = std::fs::symlink_metadata(&path).unwrap();
            assert!(meta.is_file() && !meta.file_type().is_symlink());
            assert_eq!(
                &std::fs::read(path).unwrap(),
                bytes,
                "fixture {relative} differs; regenerate intentionally"
            );
        }
        return;
    }
    std::fs::create_dir(root).unwrap();
    for (relative, bytes) in expected {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .open(path)
            .unwrap();
        file.write_all(bytes).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_millis(RECORDED_MODIFIED_MILLIS))
            .unwrap();
    }
}
pub(crate) fn source(topology: Topology, tail: bool) -> Source {
    let parent = std::env::temp_dir().join(format!(
        "prisena-delta-checkpoint-host-{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        NEXT_SOURCE.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&parent).unwrap();
    let root = parent.join(CHECKPOINT_FIXTURE_NAME);
    write_files(&root, &fixture_files(topology, tail));
    Source {
        root: root.canonicalize().unwrap(),
        cleanup: Some(parent),
    }
}
pub(super) fn recording() -> Source {
    let files = fixture_files(Topology::JsonSidecar, true);
    let tracked = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data")
        .canonicalize()
        .unwrap()
        .join(CHECKPOINT_FIXTURE_NAME);
    write_files(&tracked, &files);
    let parent = PathBuf::from("/tmp/prisena-browser-mock");
    std::fs::create_dir_all(&parent).unwrap();
    let root = parent.join(CHECKPOINT_FIXTURE_NAME);
    write_files(&root, &files);
    Source {
        root: root.canonicalize().unwrap(),
        cleanup: None,
    }
}
