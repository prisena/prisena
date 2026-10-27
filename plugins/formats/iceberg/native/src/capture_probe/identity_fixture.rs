//! Trusted real Manifest/Parquet producer for finite identity source tests.
//! Actual row values are ONLY caller-written Parquet or typed Manifest slots.
use super::*;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IdentityPartitionFixture {
    PhysicalWins,
    Constants,
    NullAndUnicode,
    RequiredConstants,
    RequiredNull,
    WrongPhysicalId,
}
fn json_field<'a>(record: &'a mut serde_json::Value, name: &str) -> &'a mut serde_json::Value {
    record["fields"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|f| f["name"] == name)
        .unwrap()
}
/// Both paths intentionally say part-N, never the actual typed partition value.
/// Includes five scalar Identity source fields, separate partition field IDs
/// and names, NULL slots and real empty/Unicode strings. No path decoding.
pub fn write_identity_partition_row_fixture(
    root: &Path,
    bytes: &[u8],
    rows: u64,
    mode: IdentityPartitionFixture,
) -> std::io::Result<()> {
    write_row_fixture(root, bytes, rows)?;
    let required = matches!(
        mode,
        IdentityPartitionFixture::RequiredConstants | IdentityPartitionFixture::RequiredNull
    );
    let schema = serde_json::json!({"type":"struct","schema-id":0,"fields":[
        {"id":1,"name":"id","type":"long","required":false},
        {"id":2,"name":"region","type":"string","required":required},
        {"id":3,"name":"flag","type":"boolean","required":false},
        {"id":4,"name":"code","type":"int","required":false},
        {"id":5,"name":"serial","type":"long","required":false},
        {"id":6,"name":"measure","type":"double","required":false}
    ]});
    let fields = serde_json::json!([
        {"source-id":2,"field-id":1000,"name":"part_region","transform":"identity"},
        {"source-id":3,"field-id":1001,"name":"part_flag","transform":"identity"},
        {"source-id":4,"field-id":1002,"name":"part_code","transform":"identity"},
        {"source-id":5,"field-id":1003,"name":"part_serial","transform":"identity"},
        {"source-id":6,"field-id":1004,"name":"part_measure","transform":"identity"}
    ]);
    let manifest_path = root.join("metadata/manifest.avro");
    let original = std::fs::read(&manifest_path)?;
    let reader = apache_avro::Reader::new(original.as_slice()).unwrap();
    let mut writer = serde_json::to_value(reader.writer_schema())?;
    let data = json_field(&mut writer, "data_file");
    json_field(&mut data["type"], "partition")["type"]["fields"] = serde_json::json!([
        {"name":"part_region","type":["null","string"],"default":null,"field-id":1000},
        {"name":"part_flag","type":["null","boolean"],"default":null,"field-id":1001},
        {"name":"part_code","type":["null","int"],"default":null,"field-id":1002},
        {"name":"part_serial","type":["null","long"],"default":null,"field-id":1003},
        {"name":"part_measure","type":["null","double"],"default":null,"field-id":1004}
    ]);
    let writer = apache_avro::Schema::parse_str(&serde_json::to_string(&writer)?).unwrap();
    let mut metadata = reader
        .user_metadata()
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect::<Vec<_>>();
    metadata.iter_mut().find(|(k, _)| k == "schema").unwrap().1 = serde_json::to_vec(&schema)?;
    metadata
        .iter_mut()
        .find(|(k, _)| k == "partition-spec")
        .unwrap()
        .1 = serde_json::to_vec(&fields)?;
    let mut values = reader.collect::<Result<Vec<_>, _>>().unwrap();
    for value in &mut values {
        let Value::Record(entry) = value else {
            unreachable!()
        };
        let status = match entry.iter().find(|(k, _)| k == "status").unwrap().1 {
            Value::Int(v) => v,
            _ => unreachable!(),
        };
        let Value::Record(data) = &mut entry.iter_mut().find(|(k, _)| k == "data_file").unwrap().1
        else {
            unreachable!()
        };
        let is_first = status != 1;
        let region = if is_first
            && matches!(
                mode,
                IdentityPartitionFixture::NullAndUnicode | IdentityPartitionFixture::RequiredNull
            ) {
            Value::Union(0, Box::new(Value::Null))
        } else {
            Value::Union(
                1,
                Box::new(Value::String(
                    if mode == IdentityPartitionFixture::PhysicalWins {
                        "manifest-DIFFERENT-東".into()
                    } else if is_first {
                        String::new()
                    } else {
                        "分区-東".into()
                    },
                )),
            )
        };
        let some = |v| Value::Union(1, Box::new(v));
        data.iter_mut().find(|(k, _)| k == "partition").unwrap().1 = Value::Record(vec![
            ("part_region".into(), region),
            ("part_flag".into(), some(Value::Boolean(is_first))),
            (
                "part_code".into(),
                some(Value::Int(if is_first { i32::MIN } else { i32::MAX })),
            ),
            (
                "part_serial".into(),
                some(Value::Long(if is_first {
                    9_000_000_007
                } else {
                    -9_000_000_007
                })),
            ),
            (
                "part_measure".into(),
                some(Value::Double(if is_first { 1.5 } else { -0.0 })),
            ),
        ]);
    }
    let refs = metadata
        .iter()
        .map(|(k, v)| (k.as_str(), v.clone()))
        .collect::<Vec<_>>();
    let manifest = fixtures::body(writer, values, &refs, Codec::Null);
    std::fs::write(&manifest_path, &manifest.bytes)?;
    let list_path = root.join("metadata/list.avro");
    let original = std::fs::read(&list_path)?;
    let reader = apache_avro::Reader::new(original.as_slice()).unwrap();
    let writer = reader.writer_schema().clone();
    let metadata = reader
        .user_metadata()
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect::<Vec<_>>();
    let mut values = reader.collect::<Result<Vec<_>, _>>().unwrap();
    for value in &mut values {
        let Value::Record(fields) = value else {
            unreachable!()
        };
        fields
            .iter_mut()
            .find(|(k, _)| k == "manifest_length")
            .unwrap()
            .1 = Value::Long(i64::try_from(manifest.bytes.len()).unwrap());
    }
    let refs = metadata
        .iter()
        .map(|(k, v)| (k.as_str(), v.clone()))
        .collect::<Vec<_>>();
    let list = fixtures::body(writer, values, &refs, Codec::Null);
    std::fs::write(list_path, list.bytes)?;
    let selected = root.join("metadata/selected.json");
    let mut table: serde_json::Value = serde_json::from_slice(&std::fs::read(&selected)?)?;
    table["schemas"] = serde_json::json!([schema]);
    table["last-column-id"] = 6.into();
    table["partition-specs"] = serde_json::json!([{"spec-id":0,"fields":fields}]);
    table["last-partition-id"] = 1004.into();
    let raw = serde_json::to_vec(&table)?;
    assert!(raw.len() <= prisena_iceberg::MAX_METADATA_BYTES);
    std::fs::write(selected, raw)
}
