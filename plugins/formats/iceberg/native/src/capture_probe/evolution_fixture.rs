//! Trusted fixture producer only: original old Manifest schema and actual
//! physical data stay old, raw selected metadata explicitly selects new schema.
use super::*;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FlatEvolutionFixture {
    AddNullable,
    PromoteAndAddNullable,
    ReversePromotion,
    MissingRequired,
    WrongPhysicalId,
}
/// Physical Parquet bytes are caller-produced. This helper neither decodes them
/// nor claims rows: real reader/Host tests separately prove the values/counts.
pub fn write_flat_evolution_row_fixture(
    root: &Path,
    bytes: &[u8],
    rows: u64,
    mode: FlatEvolutionFixture,
) -> std::io::Result<()> {
    write_row_fixture(root, bytes, rows)?;
    let old_type = if matches!(
        mode,
        FlatEvolutionFixture::AddNullable | FlatEvolutionFixture::ReversePromotion
    ) {
        "long"
    } else {
        "int"
    };
    let old = serde_json::json!({"type":"struct","schema-id":0,"fields":[
        {"id":1,"name":"id","required":false,"type":old_type},
        {"id":2,"name":"region","required":false,"type":"string"}
    ]});
    let manifest_path = root.join("metadata/manifest.avro");
    let original = std::fs::read(&manifest_path)?;
    let reader = apache_avro::Reader::new(original.as_slice()).unwrap();
    let writer = reader.writer_schema().clone();
    let mut metadata = reader
        .user_metadata()
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect::<Vec<_>>();
    metadata.iter_mut().find(|(k, _)| k == "schema").unwrap().1 = serde_json::to_vec(&old)?;
    let values = reader.collect::<Result<Vec<_>, _>>().unwrap();
    // Existing data fixture declares NO statistics, real stored extents and
    // real caller row_count. Only the original header schema changes here.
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
        for (name, value) in fields {
            if name == "manifest_length" {
                *value = Value::Long(i64::try_from(manifest.bytes.len()).unwrap());
            }
        }
    }
    let refs = metadata
        .iter()
        .map(|(k, v)| (k.as_str(), v.clone()))
        .collect::<Vec<_>>();
    let list = fixtures::body(writer, values, &refs, Codec::Null);
    std::fs::write(list_path, list.bytes)?;
    let selected = root.join("metadata/selected.json");
    let mut table: serde_json::Value = serde_json::from_slice(&std::fs::read(&selected)?)?;
    let mut current = old.clone();
    current["schema-id"] = 1.into();
    current["fields"][0]["type"] = if mode == FlatEvolutionFixture::ReversePromotion {
        "int"
    } else {
        "long"
    }
    .into();
    for (id, name, ty) in [
        (3, "added_b", "boolean"),
        (4, "added_i", "int"),
        (5, "added_l", "long"),
        (6, "added_d", "double"),
        (7, "added_s", "string"),
    ] {
        current["fields"].as_array_mut().unwrap().push(serde_json::json!({"id":id,"name":name,"required":mode==FlatEvolutionFixture::MissingRequired&&id==3,"type":ty}));
    }
    table["schemas"] = serde_json::json!([old, current]);
    table["current-schema-id"] = 1.into();
    table["last-column-id"] = 7.into();
    let selected_id = table["current-snapshot-id"].clone();
    table["snapshots"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|s| s["snapshot-id"] == selected_id)
        .unwrap()["schema-id"] = 1.into();
    let raw = serde_json::to_vec(&table)?;
    assert!(raw.len() <= prisena_iceberg::MAX_METADATA_BYTES);
    std::fs::write(selected, raw)
}
