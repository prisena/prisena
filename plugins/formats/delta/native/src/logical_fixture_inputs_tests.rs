//! Conversion-only units over real leaf replay; no native source/row authority.
use super::*;
use prisena_delta::{
    DeltaInput, DeltaListingLimits, DeltaLogEntry, DeltaLogEntryKind, DeltaOpenBudget,
};
use serde_json::{Value, json};
use std::sync::Arc;

struct MemoryLog(Arc<[u8]>);
impl DeltaInput for MemoryLog {
    type Error = std::convert::Infallible;
    fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
        Ok(vec![DeltaLogEntry {
            name: "00000000000000000000.json".into(),
            kind: DeltaLogEntryKind::File,
            bytes: self.0.len() as u64,
        }])
    }
    fn capture(&mut self, _: &str, max: usize) -> Result<Arc<[u8]>, Self::Error> {
        assert!(self.0.len() <= max);
        Ok(self.0.clone())
    }
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}
fn replay(
    v2: bool,
    partition: Option<&str>,
    tags: Option<Value>,
    config: Value,
) -> (DeltaInspection, Vec<u8>) {
    let protocol = if v2 {
        json!({"protocol":{"minReaderVersion":3,"minWriterVersion":7,"readerFeatures":["v2Checkpoint"],"writerFeatures":["v2Checkpoint","domainMetadata"]}})
    } else {
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}})
    };
    let schema=json!({"type":"struct","fields":[{"name":"region","type":"string","nullable":true,"metadata":{}}]}).to_string();
    let metadata = json!({"metaData":{"id":"original-id","name":"original name","description":"original description","createdTime":1234,"format":{"provider":"parquet","options":{}},"schemaString":schema,"partitionColumns":["region"],"configuration":config}});
    let mut add = json!({"add":{"path":"part%20one.parquet","size":12,"modificationTime":4321,"dataChange":false,"partitionValues":{"region":partition},"stats":"{\"numRecords\":0}"}});
    if let Some(tags) = tags {
        add["add"]["tags"] = tags;
    }
    let bytes = [
        protocol,
        metadata,
        add,
        json!({"commitInfo":{"original":{"ignoredTree":[[1,2],[3,4]]}}}),
    ]
    .into_iter()
    .map(|v| v.to_string() + "\n")
    .collect::<String>()
    .into_bytes();
    let i = prisena_delta::inspect(
        &mut MemoryLog(Arc::from(bytes.as_slice())),
        &DeltaOpenBudget::default(),
    )
    .unwrap();
    (i, bytes)
}
#[test]
fn official_borrowed_visitors_preserve_original_values_and_optional_feature_policy() {
    for v2 in [false, true] {
        for value in [None, Some(""), Some("null"), Some("east")] {
            let (i, bytes) = replay(
                v2,
                value,
                Some(json!({"real":"tag","nullable":null})),
                json!({"custom.property":"kept"}),
            );
            borrowed_profile(&i).unwrap();
            let inputs = original_inputs(&i, &bytes).unwrap();
            assert_eq!(inputs.protocol.min_reader_version(), if v2 { 3 } else { 1 });
            assert_eq!(inputs.protocol.min_writer_version(), if v2 { 7 } else { 2 });
            assert_eq!(inputs.protocol.reader_features().is_some(), v2);
            assert_eq!(inputs.protocol.writer_features().is_some(), v2);
            assert_eq!(inputs.metadata.id(), i.metadata.id);
            assert_eq!(inputs.metadata.name(), i.metadata.name.as_deref());
            assert_eq!(
                inputs.metadata.description(),
                i.metadata.description.as_deref()
            );
            assert_eq!(inputs.metadata.created_time(), i.metadata.created_time);
            assert_eq!(inputs.metadata.schema_string(), &i.metadata.schema.raw);
            assert_eq!(
                inputs.metadata.partition_columns(),
                &i.metadata.partition_columns
            );
            assert_eq!(
                inputs
                    .metadata
                    .configuration()
                    .get("custom.property")
                    .map(String::as_str),
                Some("kept")
            );
            // Action is an independent test oracle only; production constructor
            // source has no Action decoder or CommitInfo Value materialization.
            let old = serde_json::Deserializer::from_slice(&bytes)
                .into_iter::<deltalake_core::kernel::Action>()
                .map(Result::unwrap)
                .find_map(|v| {
                    if let deltalake_core::kernel::Action::Add(a) = v {
                        Some(a)
                    } else {
                        None
                    }
                })
                .unwrap();
            let actual = &inputs.adds[0];
            assert_eq!(actual.path, old.path);
            assert_eq!(actual.size, old.size);
            assert_eq!(actual.modification_time, old.modification_time);
            assert_eq!(actual.data_change, old.data_change);
            assert_eq!(actual.partition_values, old.partition_values);
            assert_eq!(actual.stats, old.stats);
            assert_eq!(actual.tags, old.tags);
            assert!(actual.deletion_vector.is_none());
        }
    }
}
#[test]
fn original_tag_presence_and_values_match_official_action_exactly() {
    for tags in [
        None,
        Some(Value::Null),
        Some(json!({})),
        Some(json!({"real":"value"})),
        Some(json!({"nullable":null})),
    ] {
        let (i, bytes) = replay(false, None, tags, json!({}));
        borrowed_profile(&i).unwrap();
        let original = serde_json::Deserializer::from_slice(&bytes)
            .into_iter::<deltalake_core::kernel::Action>()
            .map(Result::unwrap)
            .find_map(|v| {
                if let deltalake_core::kernel::Action::Add(a) = v {
                    Some(a)
                } else {
                    None
                }
            })
            .unwrap();
        let actual = original_inputs(&i, &bytes).unwrap();
        assert_eq!(
            actual.adds[0].tags, original.tags,
            "None/Some(empty)/Some(values) must be exact"
        );
    }
}
#[test]
fn closed_domains_and_unsupported_input_representations_refuse_before_conversion() {
    assert!(byte_domain(32768, 8192));
    assert!(!byte_domain(32769, 8192));
    assert!(!byte_domain(32768, 8193));
    let (mut i, _) = replay(false, None, Some(json!({})), json!({}));
    // The leaf already rejects null configuration in genuine source JSON.
    // Exercise this conversion guard with an explicit unit-only mutation.
    i.metadata.configuration.insert("custom.null".into(), None);
    assert!(borrowed_profile(&i).is_err());
    i.metadata.configuration.clear();
    i.active_files[0].size = u64::MAX;
    assert!(borrowed_profile(&i).is_err());
    i.active_files[0].size = 12;
    i.history[0].counts.remove = 1;
    assert!(borrowed_profile(&i).is_err());
}
#[test]
fn canonical_root_geometry_round_trips_raw_segments_without_filesystem_access() {
    for path in [
        "/",
        "/not-created-constructor-path/plain",
        "/not-created-constructor-path/a b#?%2F/列",
    ] {
        let raw = canonical_root_text(Path::new(path)).unwrap();
        let url = canonical_root_url(raw).unwrap();
        assert_eq!(url.get_url().to_file_path().unwrap(), Path::new(path));
        assert!(url.get_url().path().ends_with('/'));
        assert!(url.get_url().query().is_none() && url.get_url().fragment().is_none());
    }
    let url = canonical_root_url("/tmp/a b#?%2F/列").unwrap();
    assert_eq!(url.as_str(), "file:///tmp/a%20b%23%3F%252F/%E5%88%97/");
    for bad in [
        ".",
        "relative",
        "~/x",
        "/a/../b",
        "/a/./b",
        "/a//b",
        "/a/",
        "//host/x",
        "/a\0b",
        "/a\tb",
        "/a\u{7f}b",
    ] {
        assert!(canonical_root_text(Path::new(bad)).is_none(), "{bad:?}");
    }
}

// Rewrite real source JSON, then use the unchanged bounded leaf admission.
// These cases reach the constructor guard with genuine leaf-produced state.
fn original_log_with_schema_change(change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let (_, bytes) = replay(false, None, Some(json!({})), json!({}));
    let mut actions = serde_json::Deserializer::from_slice(&bytes)
        .into_iter::<Value>()
        .map(Result::unwrap)
        .collect::<Vec<_>>();
    let mut schema: Value =
        serde_json::from_str(actions[1]["metaData"]["schemaString"].as_str().unwrap()).unwrap();
    change(&mut schema);
    actions[1]["metaData"]["schemaString"] = Value::String(schema.to_string());
    actions
        .into_iter()
        .map(|v| v.to_string() + "\n")
        .collect::<String>()
        .into_bytes()
}

#[test]
fn genuine_leaf_missing_metadata_is_refused_before_official_conversion() {
    let (valid, _) = replay(false, None, Some(json!({})), json!({}));
    borrowed_profile(&valid).unwrap();
    let bytes = original_log_with_schema_change(|s| {
        s["fields"][0].as_object_mut().unwrap().remove("metadata");
    });
    let admitted = prisena_delta::inspect(
        &mut MemoryLog(Arc::from(bytes)),
        &DeltaOpenBudget::default(),
    )
    .unwrap();
    assert!(matches!(
        classify_no_dv_source_candidate(&admitted, || Ok::<(), std::convert::Infallible>(())),
        Ok(DeltaSourceCandidate::FlatScalarStringPartitionNoDvV1)
    ));
    assert_eq!(
        borrowed_profile(&admitted),
        Err("flat explicit unique ASCII field profile")
    );
    // Missing nullable is already rejected by the leaf; it is not a newly
    // discovered gap in the held-source chain or constructor guard authority.
    let bytes = original_log_with_schema_change(|s| {
        s["fields"][0].as_object_mut().unwrap().remove("nullable");
    });
    assert!(
        prisena_delta::inspect(
            &mut MemoryLog(Arc::from(bytes)),
            &DeltaOpenBudget::default()
        )
        .is_err()
    );
}

#[test]
fn genuine_leaf_case_distinct_names_are_checked_for_constructor_case_collisions() {
    for (second_name, allowed) in [("other", true), ("Region", false), ("REGION", false)] {
        let bytes = original_log_with_schema_change(|s| {
            let mut second = s["fields"][0].clone();
            second["name"] = Value::String(second_name.into());
            s["fields"].as_array_mut().unwrap().push(second);
        });
        let admitted = prisena_delta::inspect(
            &mut MemoryLog(Arc::from(bytes)),
            &DeltaOpenBudget::default(),
        )
        .unwrap();
        assert!(matches!(
            classify_no_dv_source_candidate(&admitted, || Ok::<(), std::convert::Infallible>(())),
            Ok(DeltaSourceCandidate::FlatScalarStringPartitionNoDvV1)
        ));
        assert_eq!(
            borrowed_profile(&admitted).is_ok(),
            allowed,
            "{second_name}"
        );
    }
}
