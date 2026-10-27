//! Trusted parent-only ORIGINAL V1 OCF writer + raw JSON declarations. No
//! normalized TableMetadata serialization can synthesize missing declarations.
use super::*;

#[derive(Clone, Copy, Debug)]
pub enum V1MetadataFixture {
    SingularDefaults,
    PluralDeclared,
    LegacyManifestArray,
    NonCanonicalList,
}
/// Rewrite an unopened CompleteSource fixture in-place, retaining inode identity
/// for real FD oracles. Caller-owned parent setup precedes every cold child.
pub fn write_v1_metadata_fixture(
    root: &Path,
    codec: MetadataFixtureCodec,
    form: V1MetadataFixture,
) -> std::io::Result<()> {
    let manifest = fixtures::empty_partition_fixture(FormatVersion::V1, true, codec.apache()).0;
    std::fs::write(root.join("metadata/manifest.avro"), &manifest.bytes)?;
    let mut list = fixtures::list_fixture(FormatVersion::V1, true, codec.apache());
    const ID: i64 = 9_007_199_254_740_993;
    for value in &mut list.values {
        let Value::Record(fields) = value else {
            unreachable!()
        };
        for (name, value) in fields {
            match name.as_str() {
                "manifest_path" => *value = Value::String("metadata/manifest.avro".into()),
                "manifest_length" => {
                    *value = Value::Long(i64::try_from(manifest.bytes.len()).unwrap())
                }
                "added_snapshot_id" => *value = Value::Long(ID),
                "partitions" => *value = Value::Union(0, Box::new(Value::Null)),
                _ => (),
            }
        }
    }
    // Parent uses the exact original canonical schema under its separate
    // process owner. The child never calls this fixture setup or prewarms it.
    let mut writer = crate::official_quote::bootstrap::ensure_v1_schema()
        .unwrap()
        .clone();
    if matches!(form, V1MetadataFixture::NonCanonicalList) {
        // A valid noncanonical writer needs official resolver projection. The
        // initial native V1 family must refuse it, not silently skip resolution.
        let apache_avro::Schema::Record(record) = &mut writer else {
            unreachable!()
        };
        let extra = apache_avro::schema::RecordField {
            name: "future_extra".into(),
            schema: apache_avro::Schema::Long,
            doc: None,
            aliases: Vec::new(),
            default: None,
            custom_attributes: Default::default(),
        };
        let index = record.fields.len();
        record.fields.push(extra);
        record.lookup.insert("future_extra".into(), index);
        for value in &mut list.values {
            let Value::Record(fields) = value else {
                unreachable!()
            };
            fields.push(("future_extra".into(), Value::Long(7)));
        }
    }
    let list = fixtures::body(
        writer,
        list.values,
        &[
            ("snapshot-id", ID.to_string().into_bytes()),
            ("format-version", b"1".to_vec()),
        ],
        codec.apache(),
    );
    std::fs::write(root.join("metadata/list.avro"), list.bytes)?;
    let mut metadata = serde_json::json!({
        "format-version":1,"location":root.to_str().unwrap(),"last-updated-ms":1735689600000i64,"last-column-id":2,
        "schema":{"type":"struct","fields":[{"id":1,"name":"id","required":false,"type":"long"},{"id":2,"name":"region","required":false,"type":"string"}]},
        "current-snapshot-id":ID,
        "snapshots":[{"snapshot-id":ID,"timestamp-ms":1735689600000i64,"manifest-list":"metadata/list.avro"},
          {"snapshot-id":ID-1,"timestamp-ms":1735689599999i64,"manifest-list":"metadata/never-open-history-list.avro"}],
        "snapshot-log":[{"timestamp-ms":1735689600000i64,"snapshot-id":ID}],"metadata-log":[]
    });
    match form {
        V1MetadataFixture::PluralDeclared => {
            metadata["schema"]["schema-id"] = 0.into();
            metadata["schemas"] = serde_json::json!([metadata["schema"].clone()]);
            metadata["current-schema-id"] = 0.into();
            metadata["table-uuid"] = "00000000-0000-0000-0000-000000000001".into();
            metadata["partition-specs"] = serde_json::json!([{"spec-id":0,"fields":[]}]);
            metadata["default-spec-id"] = 0.into();
            metadata["last-partition-id"] = 0.into();
            metadata["sort-orders"] = serde_json::json!([{"order-id":0,"fields":[]}]);
            metadata["default-sort-order-id"] = 0.into();
        }
        V1MetadataFixture::LegacyManifestArray => {
            for snapshot in metadata["snapshots"].as_array_mut().unwrap() {
                snapshot.as_object_mut().unwrap().remove("manifest-list");
                snapshot["manifests"] = serde_json::json!(["metadata/manifest.avro"]);
            }
        }
        _ => (),
    }
    let raw = serde_json::to_vec(&metadata)?;
    assert!(raw.len() <= prisena_iceberg::MAX_METADATA_BYTES);
    std::fs::write(root.join("metadata/selected.json"), raw)
}
