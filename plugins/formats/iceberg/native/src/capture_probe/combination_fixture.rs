//! Trusted real byte producers only. No reader/authority or budget substitute.
use super::*;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvolutionDeleteFamily {
    Position,
    Equality,
    Mixed,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EvolutionDeleteOptions {
    pub family: EvolutionDeleteFamily,
    pub identity: bool,
    pub null_partition_a: bool,
    pub empty_partition_a: bool,
    pub required_region: bool,
    pub existing_sequence: i64,
    pub new_data_sequence: i64,
}
fn fields(value: &mut Value) -> &mut Vec<(String, Value)> {
    let Value::Record(v) = value else {
        unreachable!()
    };
    v
}
fn json_field<'a>(v: &'a mut serde_json::Value, name: &str) -> &'a mut serde_json::Value {
    v["fields"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|f| f["name"] == name)
        .unwrap()
}
/// Reuse genuine existing writer paths then preserve actual old data Header0,
/// new delete Header1, selected raw schema1 and actual typed partition slots.
/// Position/equality bytes and their row counts are independently caller-written.
pub fn write_evolution_delete_fixture(
    root: &Path,
    data: [(&[u8], u64); 2],
    equalities: [(&[u8], u64); 2],
    positions: [(&[u8], u64); 2],
    equality_ids: &[i32],
    options: EvolutionDeleteOptions,
) -> std::io::Result<()> {
    let EvolutionDeleteOptions {
        family,
        identity,
        null_partition_a,
        empty_partition_a,
        required_region,
        existing_sequence,
        new_data_sequence,
    } = options;
    let old = serde_json::json!({"type":"struct","schema-id":0,"fields":[
        {"id":1,"name":"id_before_rename","required":false,"type":"int"},
        {"id":2,"name":"region","required":false,"type":"string"}
    ]});
    let mut logical = serde_json::json!({"type":"struct","schema-id":1,"fields":[
        {"id":1,"name":"id","required":false,"type":"long"},
        {"id":2,"name":"region","required":false,"type":"string"},
        {"id":3,"name":"extra","required":false,"type":"string"}
    ]});
    logical["fields"][1]["required"] = required_region.into();
    let mut setup = logical.clone();
    setup["schema-id"] = 0.into();
    let setup = serde_json::to_string(&setup)?;
    super::write_equality_row_fixture(
        root,
        data,
        equalities,
        equality_ids,
        &setup,
        existing_sequence,
    )?;
    super::add_mixed_position_row_fixture(root, positions, &setup, true)?;
    let spec = if identity {
        serde_json::json!([{"source-id":2,"field-id":1000,"name":"part_region","transform":"identity"}])
    } else {
        serde_json::json!([])
    };
    for (name, schema) in [
        ("manifest.avro", &old),
        ("equality-manifest.avro", &logical),
        ("positions-manifest.avro", &logical),
    ] {
        let path = root.join("metadata").join(name);
        let bytes = std::fs::read(&path)?;
        let reader = apache_avro::Reader::new(bytes.as_slice()).unwrap();
        let mut metadata = reader
            .user_metadata()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<Vec<_>>();
        metadata.iter_mut().find(|(k, _)| k == "schema").unwrap().1 = serde_json::to_vec(schema)?;
        metadata
            .iter_mut()
            .find(|(k, _)| k == "schema-id")
            .unwrap()
            .1 = schema["schema-id"].to_string().into_bytes();
        metadata
            .iter_mut()
            .find(|(k, _)| k == "partition-spec")
            .unwrap()
            .1 = serde_json::to_vec(&spec)?;
        let mut writer = serde_json::to_value(reader.writer_schema())?;
        if identity {
            json_field(
                &mut json_field(&mut writer, "data_file")["type"],
                "partition",
            )["type"]["fields"] = serde_json::json!([
                {"name":"part_region","type":["null","string"],"default":null,"field-id":1000}
            ]);
        }
        let writer = apache_avro::Schema::parse_str(&serde_json::to_string(&writer)?).unwrap();
        let mut records = reader.collect::<Result<Vec<_>, _>>().unwrap();
        for value in &mut records {
            let values = fields(value);
            let status = match values.iter().find(|(k, _)| k == "status").unwrap().1 {
                Value::Int(v) => v,
                _ => unreachable!(),
            };
            if name == "manifest.avro" && status == 1 {
                values
                    .iter_mut()
                    .find(|(k, _)| k == "sequence_number")
                    .unwrap()
                    .1 = Value::Union(1, Box::new(Value::Long(new_data_sequence)));
            }
            if identity {
                let file =
                    fields(&mut values.iter_mut().find(|(k, _)| k == "data_file").unwrap().1);
                file.iter_mut().find(|(k, _)| k == "partition").unwrap().1 = Value::Record(vec![(
                    "part_region".into(),
                    if status != 1 && null_partition_a {
                        Value::Union(0, Box::new(Value::Null))
                    } else {
                        Value::Union(
                            1,
                            Box::new(Value::String(if status == 1 {
                                "分区-B".into()
                            } else if empty_partition_a {
                                String::new()
                            } else {
                                "manifest-A".into()
                            })),
                        )
                    },
                )]);
            }
        }
        let metadata = metadata
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect::<Vec<_>>();
        let body = fixtures::body(writer, records, &metadata, Codec::Null);
        std::fs::write(path, body.bytes)?;
    }
    let path = root.join("metadata/list.avro");
    let bytes = std::fs::read(&path)?;
    let reader = apache_avro::Reader::new(bytes.as_slice()).unwrap();
    let writer = reader.writer_schema().clone();
    let metadata = reader
        .user_metadata()
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect::<Vec<_>>();
    let mut records = reader.collect::<Result<Vec<_>, _>>().unwrap();
    records.retain(|value| {
        let Value::Record(values) = value else {
            unreachable!()
        };
        let Value::String(path) = &values.iter().find(|(k, _)| k == "manifest_path").unwrap().1
        else {
            unreachable!()
        };
        !((family == EvolutionDeleteFamily::Position && path.contains("equality-manifest"))
            || (family == EvolutionDeleteFamily::Equality && path.contains("positions-manifest")))
    });
    for value in &mut records {
        let values = fields(value);
        let Value::String(member) = &values.iter().find(|(k, _)| k == "manifest_path").unwrap().1
        else {
            unreachable!()
        };
        let length = std::fs::metadata(root.join(member))?.len();
        values
            .iter_mut()
            .find(|(k, _)| k == "manifest_length")
            .unwrap()
            .1 = Value::Long(i64::try_from(length).unwrap());
    }
    let metadata = metadata
        .iter()
        .map(|(k, v)| (k.as_str(), v.clone()))
        .collect::<Vec<_>>();
    let list = fixtures::body(writer, records, &metadata, Codec::Null);
    std::fs::write(path, list.bytes)?;
    let path = root.join("metadata/selected.json");
    let mut table: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    table["schemas"] = serde_json::json!([old, logical]);
    table["current-schema-id"] = 1.into();
    table["last-column-id"] = 3.into();
    table["partition-specs"] = serde_json::json!([{"spec-id":0,"fields":spec}]);
    table["last-partition-id"] = (if identity { 1000 } else { 999 }).into();
    let current = table["current-snapshot-id"].clone();
    table["snapshots"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|s| s["snapshot-id"] == current)
        .unwrap()["schema-id"] = 1.into();
    let bytes = serde_json::to_vec(&table)?;
    assert!(bytes.len() <= prisena_iceberg::MAX_METADATA_BYTES);
    std::fs::write(path, bytes)
}
