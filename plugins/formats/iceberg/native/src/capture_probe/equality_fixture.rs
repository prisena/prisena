//! Trusted disposable writer inputs; never reader/source/normalization authority.
use super::*;
fn status(value: &Value) -> usize {
    let Value::Record(fields) = value else {
        unreachable!()
    };
    let Value::Int(status) = &fields.iter().find(|(name, _)| name == "status").unwrap().1 else {
        unreachable!()
    };
    *status as usize
}
fn record(value: &mut Value) -> &mut Vec<(String, Value)> {
    let Value::Record(value) = value else {
        unreachable!()
    };
    value
}
fn write_manifest(
    mut fixture: fixtures::Fixture,
    schema_json: &str,
    equality_ids: Option<&[i32]>,
    bodies: [(&[u8], u64); 2],
    existing_sequence: Option<i64>,
    path_prefix: &str,
) -> fixtures::Fixture {
    let reader = apache_avro::Reader::new(fixture.bytes.as_slice()).unwrap();
    let mut metadata = reader
        .user_metadata()
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect::<Vec<_>>();
    drop(reader);
    metadata
        .iter_mut()
        .find(|(key, _)| key == "schema")
        .unwrap()
        .1 = schema_json.as_bytes().to_vec();
    if equality_ids.is_some() {
        // Existing subset fixture schemas omit this optional field. Add ONLY
        // the V2 equality_ids135/list-element136 field to this fresh writer.
        // Existing fixture/schema/byte contracts remain byte-for-byte unchanged.
        let mut writer: serde_json::Value = serde_json::to_value(&fixture.writer).unwrap();
        let data = writer["fields"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|field| field["name"] == "data_file")
            .unwrap();
        data["type"]["fields"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "name":"equality_ids","field-id":135,"default":null,
                "type":["null",{"type":"array","items":"int","element-id":136}]
            }));
        fixture.writer = apache_avro::Schema::parse_str(&writer.to_string()).unwrap();
    }
    fixture.values.sort_by_key(status); // actual older data Task precedes newer
    for value in &mut fixture.values {
        let index = status(value);
        let fields = record(value);
        if index == 0
            && let Some(sequence) = existing_sequence
        {
            fields
                .iter_mut()
                .find(|(name, _)| name == "sequence_number")
                .unwrap()
                .1 = Value::Union(1, Box::new(Value::Long(sequence)));
        }
        let file = &mut fields
            .iter_mut()
            .find(|(name, _)| name == "data_file")
            .unwrap()
            .1;
        let file = record(file);
        for (name, value) in file.iter_mut() {
            match name.as_str() {
                "file_path" => *value = Value::String(format!("{path_prefix}-{index}.parquet")),
                "file_size_in_bytes" if index < 2 => {
                    *value = Value::Long(bodies[index].0.len().try_into().unwrap())
                }
                "record_count" if index < 2 => {
                    *value = Value::Long(bodies[index].1.try_into().unwrap())
                }
                _ => (),
            }
        }
        if let Some(ids) = equality_ids {
            file.push((
                "equality_ids".into(),
                Value::Union(
                    1,
                    Box::new(Value::Array(ids.iter().copied().map(Value::Int).collect())),
                ),
            ));
        }
    }
    let refs = metadata
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect::<Vec<_>>();
    fixtures::body(fixture.writer, fixture.values, &refs, Codec::Null)
}
/// Actual fresh V2 table with two data files and two equality-delete bodies.
/// Existing data has caller-selected4 or5, added data inherits7; deletes have
/// existing5 and added7. Official planning must use strict EQ sequence >.
/// All buffers/Avro/JSON writer work occurs before Open, outside source billing.
pub fn write_equality_row_fixture(
    root: &Path,
    data: [(&[u8], u64); 2],
    deletes: [(&[u8], u64); 2],
    equality_ids: &[i32],
    schema_json: &str,
    existing_data_sequence: i64,
) -> std::io::Result<()> {
    assert!(matches!(existing_data_sequence, 4 | 5));
    assert!(!equality_ids.is_empty());
    super::write_row_fixture(root, data[0].0, data[0].1)?;
    std::fs::write(root.join("data/part-1.parquet"), data[1].0)?;
    std::fs::create_dir(root.join("delete"))?;
    for (index, (body, _)) in deletes.iter().enumerate() {
        std::fs::write(root.join(format!("delete/equality-{index}.parquet")), body)?;
    }
    let data_manifest = write_manifest(
        fixtures::local_data_fixture(data[0].0, data[0].1),
        schema_json,
        None,
        data,
        Some(existing_data_sequence),
        "data/part",
    );
    let delete_manifest = write_manifest(
        fixtures::local_file_fixture(deletes[0].0, deletes[0].1, [2, 2], false, false),
        schema_json,
        Some(equality_ids),
        deletes,
        None,
        "delete/equality",
    );
    std::fs::write(root.join("metadata/manifest.avro"), &data_manifest.bytes)?;
    std::fs::write(
        root.join("metadata/equality-manifest.avro"),
        &delete_manifest.bytes,
    )?;
    let list_path = root.join("metadata/list.avro");
    let bytes = std::fs::read(&list_path)?;
    let reader = apache_avro::Reader::new(bytes.as_slice()).unwrap();
    let writer = reader.writer_schema().clone();
    let metadata = reader
        .user_metadata()
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect::<Vec<_>>();
    let mut entries = reader.collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(entries.len(), 1);
    for (name, value) in record(&mut entries[0]) {
        match name.as_str() {
            "manifest_length" => {
                *value = Value::Long(data_manifest.bytes.len().try_into().unwrap())
            }
            "min_sequence_number" => *value = Value::Long(existing_data_sequence),
            "existing_rows_count" => *value = Value::Long(data[0].1.try_into().unwrap()),
            "added_rows_count" => *value = Value::Long(data[1].1.try_into().unwrap()),
            _ => (),
        }
    }
    let mut entry = entries[0].clone();
    for (name, value) in record(&mut entry) {
        match name.as_str() {
            "manifest_path" => *value = Value::String("metadata/equality-manifest.avro".into()),
            "manifest_length" => {
                *value = Value::Long(delete_manifest.bytes.len().try_into().unwrap())
            }
            "content" => *value = Value::Int(1),
            "min_sequence_number" => *value = Value::Long(5),
            "existing_rows_count" => *value = Value::Long(deletes[0].1.try_into().unwrap()),
            "added_rows_count" => *value = Value::Long(deletes[1].1.try_into().unwrap()),
            _ => (),
        }
    }
    entries.push(entry);
    let refs = metadata
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect::<Vec<_>>();
    let list = fixtures::body(writer, entries, &refs, Codec::Null);
    std::fs::write(list_path, list.bytes)?;
    let selected = root.join("metadata/selected.json");
    let mut metadata: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&selected)?).unwrap();
    let schema: serde_json::Value = serde_json::from_str(schema_json).unwrap();
    metadata["last-column-id"] = schema["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| field["id"].as_i64().unwrap())
        .max()
        .unwrap()
        .into();
    metadata["schemas"] = serde_json::json!([schema]);
    std::fs::write(selected, serde_json::to_vec(&metadata)?)
}

/// Add caller-written position files to a fresh unopened equality fixture.
/// The data/schema and equality bodies stay unchanged. Only actual additional
/// V2 manifest/list entries are written; this function grants no reader source.
pub fn add_mixed_position_row_fixture(
    root: &Path,
    deletes: [(&[u8], u64); 2],
    schema_json: &str,
    positions_first_in_list: bool,
) -> std::io::Result<()> {
    for (index, (body, _)) in deletes.iter().enumerate() {
        std::fs::write(root.join(format!("delete/positions-{index}.parquet")), body)?;
    }
    let positions = write_manifest(
        fixtures::local_file_fixture(deletes[0].0, deletes[0].1, [1, 1], false, false),
        schema_json,
        None,
        deletes,
        None,
        "delete/positions",
    );
    std::fs::write(
        root.join("metadata/positions-manifest.avro"),
        &positions.bytes,
    )?;
    let list_path = root.join("metadata/list.avro");
    let bytes = std::fs::read(&list_path)?;
    let reader = apache_avro::Reader::new(bytes.as_slice()).unwrap();
    let writer = reader.writer_schema().clone();
    let metadata = reader
        .user_metadata()
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect::<Vec<_>>();
    let mut entries = reader.collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(entries.len(), 2);
    let mut entry = entries[1].clone();
    for (name, value) in record(&mut entry) {
        match name.as_str() {
            "manifest_path" => *value = Value::String("metadata/positions-manifest.avro".into()),
            "manifest_length" => *value = Value::Long(positions.bytes.len().try_into().unwrap()),
            "existing_rows_count" | "deleted_rows_count" => {
                *value = Value::Long(deletes[0].1.try_into().unwrap())
            }
            "added_rows_count" => *value = Value::Long(deletes[1].1.try_into().unwrap()),
            _ => (),
        }
    }
    entries.insert(if positions_first_in_list { 1 } else { 2 }, entry);
    let refs = metadata
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect::<Vec<_>>();
    let list = fixtures::body(writer, entries, &refs, Codec::Null);
    std::fs::write(list_path, list.bytes)
}
